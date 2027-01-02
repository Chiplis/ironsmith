use super::*;

pub(crate) fn describe_counter_constraint_phrase(
    counter: crate::filter::CounterConstraint,
) -> String {
    match counter {
        crate::filter::CounterConstraint::Any => "a counter".to_string(),
        crate::filter::CounterConstraint::Typed(counter_type) => {
            with_indefinite_article(&format!("{} counter", describe_counter_type(counter_type)))
        }
        crate::filter::CounterConstraint::AtLeast {
            counter_type,
            count,
        } => {
            let count = ironsmith_core::cardinal_word(count).unwrap_or_else(|| count.to_string());
            match counter_type {
                Some(counter_type) => {
                    format!(
                        "{count} or more {} counters",
                        describe_counter_type(counter_type)
                    )
                }
                None => format!("{count} or more counters"),
            }
        }
    }
}

/// A keyword-only predicate can use possession without dropping other qualities.
pub(crate) fn describe_exact_keyword_condition(
    subject: &str,
    filter: &ObjectFilter,
) -> Option<String> {
    describe_exact_keyword_condition_with_verb(subject, filter, None)
}

/// [`describe_exact_keyword_condition`] negated: "it doesn't have first
/// strike" (Momentum Rumbler).
pub(crate) fn describe_exact_keyword_condition_negated(
    subject: &str,
    filter: &ObjectFilter,
) -> Option<String> {
    describe_exact_keyword_condition_with_verb(subject, filter, Some("doesn't have"))
}

fn describe_exact_keyword_condition_with_verb(
    subject: &str,
    filter: &ObjectFilter,
    verb: Option<&str>,
) -> Option<String> {
    let [ability] = filter.static_abilities.as_slice() else {
        return None;
    };
    let mut rest = filter.clone();
    rest.static_abilities.clear();
    if rest != ObjectFilter::default() {
        return None;
    }
    let label = describe_source_condition_static_ability(*ability)?;
    Some(match verb {
        Some(verb) => format!("{subject} {verb} {label}"),
        None => condition_clause(
            if subject == "it" {
                ConditionSubject::It
            } else {
                ConditionSubject::Named(subject.to_string())
            },
            ConditionVerb::Has,
            &label,
        ),
    })
}

pub(crate) fn describe_source_matches_keyword_condition(filter: &ObjectFilter) -> Option<String> {
    if filter.static_abilities.len() != 1
        || !filter.excluded_static_abilities.is_empty()
        || !filter.ability_markers.is_empty()
        || !filter.excluded_ability_markers.is_empty()
    {
        return None;
    }

    let label = describe_source_condition_static_ability(filter.static_abilities[0])?;
    let mut subject_filter = filter.clone();
    subject_filter.static_abilities.clear();
    let subject = subject_filter.describe();
    let subject = subject.without_article();
    if subject == "permanent" || subject == "source" {
        Some(condition_clause(ConditionSubject::Source(ironsmith_core::filter_model::this_src().to_string()), ConditionVerb::Has, &label))
    } else {
        Some(format!("this {subject} has {label}"))
    }
}

pub(crate) fn describe_source_condition_static_ability(
    ability_id: crate::static_abilities::StaticAbilityId,
) -> Option<&'static str> {
    use crate::static_abilities::StaticAbilityId::*;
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
        Tribute => Some("tribute"),
        Morph => Some("morph"),
        Disguise => Some("disguise"),
        Megamorph => Some("megamorph"),
        Shadow => Some("shadow"),
        Horsemanship => Some("horsemanship"),
        Wither => Some("wither"),
        Infect => Some("infect"),
        Changeling => Some("changeling"),
        // Every other keyword the "has <keyword>" filter reads as a static
        // ability ("if it has convoke" must not render as "a permanent with
        // convoke").
        Cascade => Some("cascade"),
        Convoke => Some("convoke"),
        Phasing => Some("phasing"),
        Protection => Some("protection"),
        _ => None,
    }
}

fn describe_single_basic_land_subtype_choice(filter: &ObjectFilter) -> Option<String> {
    if filter.subtypes.len() < 2
        || !filter.subtypes.iter().all(|subtype| {
            matches!(
                subtype,
                Subtype::Plains
                    | Subtype::Island
                    | Subtype::Swamp
                    | Subtype::Mountain
                    | Subtype::Forest
            )
        })
    {
        return None;
    }

    let mut expected = ObjectFilter::default();
    expected.zone = filter.zone;
    expected.controller = filter.controller.clone();
    expected.subtypes = filter.subtypes.clone();
    if *filter != expected {
        return None;
    }

    let choices = filter
        .subtypes
        .iter()
        .map(|subtype| with_indefinite_article(&subtype.to_string()))
        .collect::<Vec<_>>();
    Some(match choices.as_slice() {
        [left, right] => format!("{left} or {right}"),
        [first @ .., last] => format!("{}, or {last}", first.join(", ")),
        [] => return None,
    })
}

fn describe_phase_step_value_comparison(
    left: &Value,
    operator: crate::effect::ValueComparisonOperator,
    right: &Value,
) -> Option<String> {
    use crate::effect::ValueComparisonOperator::{Equal, GreaterThanOrEqual, LessThanOrEqual};

    if let (Value::CardsInLibrary(player), Equal, Value::Fixed(0)) = (left, operator, right) {
        return Some(format!(
            "{} library has no cards in it",
            describe_possessive_player_filter(player)
        ));
    }

    if let (Value::CardsInGraveyard(player), Equal | LessThanOrEqual, Value::Fixed(0)) =
        (left, operator, right)
    {
        // "Exile target card from an opponent's graveyard. If no cards are in
        // that graveyard, ...": the graveyard the referenced card was in.
        if matches!(player, PlayerFilter::OwnerOf(_)) {
            return Some("no cards are in that graveyard".to_string());
        }
        return Some(format!(
            "there are no cards in {} graveyard",
            describe_possessive_graveyard_owner_filter(player)
        ));
    }

    if let (Value::LifeTotal(player), GreaterThanOrEqual, Value::StartingLifeTotal(starting_player)) =
        (left, operator, right)
        && player == starting_player
    {
        let owner = describe_possessive_player_filter(player);
        return Some(format!(
            "{owner} life total is greater than or equal to {owner} starting life total"
        ));
    }

    if let (Value::LifeTotal(player), GreaterThanOrEqual, Value::Add(starting_total, offset)) =
        (left, operator, right)
        && let (Value::StartingLifeTotal(starting_player), Value::Fixed(offset)) =
            (starting_total.as_ref(), offset.as_ref())
        && player == starting_player
    {
        let subject = describe_player_filter(player);
        return Some(format!(
            "{} {} at least {offset} life more than {} starting life total",
            subject,
            player_verb(&subject, "have", "has"),
            describe_possessive_player_filter(player)
        ));
    }

    if let (Value::CardsInLibrary(player), GreaterThanOrEqual, Value::Fixed(count)) =
        (left, operator, right)
    {
        let subject = describe_player_filter(player);
        return Some(format!(
            "{} {} {count} or more cards in {} library",
            subject,
            player_verb(&subject, "have", "has"),
            describe_possessive_player_filter(player)
        ));
    }

    if let (Value::CardsInHand(player), Equal, Value::Fixed(count)) = (left, operator, right)
        && *count >= 0
    {
        let subject = describe_player_filter(player);
        let count = number_word(*count).unwrap_or_else(|| count.to_string());
        return Some(format!(
            "{} {} exactly {count} cards in {} hand",
            subject,
            player_verb(&subject, "have", "has"),
            describe_possessive_player_filter(player)
        ));
    }

    if let (
        Value::DamageDealtToPlayersThisTurn(PlayerFilter::You),
        GreaterThanOrEqual,
        Value::Fixed(count),
    ) = (left, operator, right)
    {
        return Some(format!("you were dealt {count} or more damage this turn"));
    }

    if let (Value::CardsDiscardedThisTurn(player), GreaterThanOrEqual, Value::Fixed(1)) =
        (left, operator, right)
    {
        let subject = match player {
            PlayerFilter::You => "you".to_string(),
            PlayerFilter::Opponent => "an opponent".to_string(),
            _ => describe_player_filter(player),
        };
        return Some(format!(
            "{} a card this turn",
            history_subject_did(player, &subject, "discarded")
        ));
    }

    if let (Value::CountersOn(spec, None), GreaterThanOrEqual, Value::Fixed(count)) =
        (left, operator, right)
        && let ChooseSpec::All(filter) = spec.unhinted()
        && *count >= 0
    {
        let mut objects = filter.clone();
        objects.zone = None;
        let description = objects.description();
        let objects = pluralize_relative_object_phrase(strip_indefinite_article(&description));
        let count = small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
        return Some(format!(
            "there are {count} or more counters among {objects}"
        ));
    }

    if let (Value::Add(first, second), GreaterThanOrEqual, Value::Fixed(count)) =
        (left, operator, right)
        && let (
            Value::Devotion {
                player: first_player,
                color: first_color,
            },
            Value::Devotion {
                player: second_player,
                color: second_color,
            },
        ) = (first.as_ref(), second.as_ref())
        && first_player == second_player
        && *count >= 0
    {
        let count = small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
        return Some(format!(
            "{} devotion to {} and {} is {count} or greater",
            describe_possessive_player_filter(first_player),
            first_color.name(),
            second_color.name()
        ));
    }

    if let (Value::Count(filter), Equal, Value::Fixed(0)) = (left, operator, right)
        && filter.zone == Some(Zone::Battlefield)
    {
        let mut objects = filter.clone();
        objects.zone = None;
        // "no opponent controls a white or blue creature".
        if objects.controller == Some(PlayerFilter::Opponent) {
            objects.controller = None;
            let description = objects.description();
            return Some(format!(
                "no opponent controls {}",
                ensure_indefinite_article(&description)
            ));
        }
        let description = objects.description();
        let objects = pluralize_relative_object_phrase(strip_indefinite_article(&description));
        if filter.has_absence_subject_surface() {
            return Some(format!("no {objects} are on the battlefield"));
        }
        return Some(format!("there are no {objects} on the battlefield"));
    }

    if let (Value::Count(filter), GreaterThanOrEqual, Value::Fixed(count)) = (left, operator, right)
        && is_source_exiled_count_filter(filter)
        && *count >= 1
    {
        let source = filter
            .source_surface
            .as_ref()
            .map(|surface| surface.display_text())
            .unwrap_or_else(|| ironsmith_core::filter_model::this_perm().to_string());
        if *count == 1 {
            return Some(format!("there are cards exiled with {source}"));
        }
        let count = small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
        return Some(format!(
            "there are {count} or more cards exiled with {source}"
        ));
    }

    None
}

fn describe_history_filter_subject(filter: &ObjectFilter, historical_default: &str) -> String {
    let mut subject_filter = filter.clone();
    subject_filter.zone = None;
    subject_filter.controller = None;
    subject_filter.owner = None;
    // Objects that left a non-battlefield zone are cards (CR 108.2); a
    // nontoken qualifier is implied by the "card" noun.
    if historical_default == "card" {
        subject_filter.nontoken = false;
    }
    // A creature subtype names the creature by itself ("a Soldier died this
    // turn").
    if !subject_filter.subtypes.is_empty() && subject_filter.card_types == [CardType::Creature] {
        subject_filter.card_types.clear();
    }
    let mut subject = describe_for_each_filter(&subject_filter);
    if subject == "permanent" && historical_default == "card" {
        subject = "card".to_string();
    }
    subject
}

thread_local! {
    /// Set while a standing gate ("as long as ...") reads this turn's history:
    /// your own history reads in the perfect ("as long as you've sacrificed
    /// an artifact this turn"), a trigger's check in the simple past.
    static PERFECT_HISTORY_CONDITIONS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Render `render` with your own turn history in the perfect tense (see
/// [`PERFECT_HISTORY_CONDITIONS`]).
pub(crate) fn with_perfect_history_conditions<T>(render: impl FnOnce() -> T) -> T {
    let previous = PERFECT_HISTORY_CONDITIONS.with(|cell| cell.replace(true));
    let rendered = render();
    PERFECT_HISTORY_CONDITIONS.with(|cell| cell.set(previous));
    rendered
}

/// "you sacrificed" / "you've sacrificed": `player` did `participle` this
/// turn, in the perfect for your own history under a standing gate.
fn history_subject_did(player: &PlayerFilter, subject: &str, participle: &str) -> String {
    if *player == PlayerFilter::You && PERFECT_HISTORY_CONDITIONS.with(std::cell::Cell::get) {
        format!("you've {participle}")
    } else {
        format!("{subject} {participle}")
    }
}

fn describe_history_player_subject(player: &PlayerFilter) -> String {
    match player {
        PlayerFilter::You => "you".to_string(),
        PlayerFilter::Any => "a player".to_string(),
        PlayerFilter::Opponent | PlayerFilter::NotYou => "an opponent".to_string(),
        other => describe_player_filter(other),
    }
}

fn describe_indefinite_history_zone(zone: &Zone) -> String {
    match zone {
        Zone::Graveyard => "a graveyard".to_string(),
        Zone::Battlefield => "the battlefield".to_string(),
        Zone::Command => "the command zone".to_string(),
        other => other.to_string(),
    }
}

fn triggering_spell_ordinal_fragment(
    query: &ironsmith_core::TurnHistoryCount,
    operator: crate::effect::ValueComparisonOperator,
    right: &Value,
) -> Option<(PlayerFilter, String)> {
    let ironsmith_core::TurnHistoryCount::SpellsCast {
        player,
        filter,
        exclude_source,
        before_triggering_spell: true,
        from_zone,
        from_outside_hand,
    } = query
    else {
        return None;
    };
    if operator != crate::effect::ValueComparisonOperator::Equal {
        return None;
    }
    let auditing = ironsmith_core::semantic_audit::semantic_audit_active();
    // The ordinal prose has no words for an origin zone.
    if auditing && (from_zone.is_some() || *from_outside_hand) {
        return None;
    }
    let Value::Fixed(prior_count) = right.unhinted() else {
        return None;
    };
    let ordinal = u32::try_from(*prior_count).ok()?.checked_add(1)?;

    let described = describe_spell_cast_condition_object(filter);
    let mut spell = strip_leading_article(&described).to_string();
    if filter.stack_kind == Some(ironsmith_core::StackObjectKind::Spell)
        && !spell
            .split(|ch: char| !ch.is_ascii_alphabetic())
            .any(|word| word.eq_ignore_ascii_case("spell"))
    {
        spell.push_str(" spell");
    }
    if *exclude_source {
        if !auditing
            && let Some(surface) = filter.source_surface.as_ref()
        {
            spell = format!("{spell} other than {}", surface.display_text());
        } else {
            spell = format!("other {spell}");
        }
    }
    Some((
        player.clone(),
        format!("the {} {spell}", ordinal_number_word(ordinal)),
    ))
}

fn describe_triggering_spell_ordinal_sentence(
    player: &PlayerFilter,
    fragments: &[String],
) -> String {
    let categories = join_with_or(fragments);
    match player {
        // Oracle words a single ordinal "it's the second creature spell you
        // cast this turn" (Vengevine, Codespell Cleric).
        PlayerFilter::You
            if fragments.len() == 1 && ironsmith_core::semantic_audit::semantic_audit_active() =>
        {
            format!("it's {categories} you cast this turn")
        }
        PlayerFilter::You => format!("it's {categories} you've cast this turn"),
        other => format!(
            "it was {categories} {} cast this turn",
            describe_history_player_subject(other)
        ),
    }
}

fn collect_triggering_spell_ordinal_fragments(
    condition: &Condition,
    fragments: &mut Vec<String>,
) -> Option<PlayerFilter> {
    if let Condition::Or(left, right) = condition {
        let left_player = collect_triggering_spell_ordinal_fragments(left, fragments)?;
        let right_player = collect_triggering_spell_ordinal_fragments(right, fragments)?;
        return (left_player == right_player).then_some(left_player);
    }
    let Condition::ValueComparison {
        left: Value::TurnHistoryCount(query),
        operator,
        right,
    } = condition
    else {
        return None;
    };
    let (player, fragment) = triggering_spell_ordinal_fragment(query, *operator, right)?;
    fragments.push(fragment);
    Some(player)
}

fn describe_turn_history_value_comparison(
    query: &ironsmith_core::TurnHistoryCount,
    operator: crate::effect::ValueComparisonOperator,
    right: &Value,
) -> Option<String> {
    use crate::effect::ValueComparisonOperator::{Equal, GreaterThan, GreaterThanOrEqual};

    // Presence-oriented prose can discard a higher threshold or a history
    // qualifier (for example a counter type or an excluded source). Audit
    // the complete query, comparator and threshold instead of that shorthand,
    // except for the queries whose prose below reads every field.
    if ironsmith_core::semantic_audit::semantic_audit_active() {
        use ironsmith_core::TurnHistoryCount as H;
        let presence_only = matches!(
            (operator, right.unhinted()),
            (GreaterThanOrEqual, Value::Fixed(1))
                | (GreaterThan, Value::Fixed(0))
                | (Equal, Value::Fixed(0))
        );
        let reads_every_field = match query {
            // The ordinal prose ("it's the second creature spell you've cast
            // this turn") reads the player, filter, source exclusion and
            // event boundary; it has no words for an origin zone.
            H::SpellsCast {
                before_triggering_spell: true,
                from_zone: None,
                from_outside_hand: false,
                ..
            } if operator == Equal => true,
            // Any other comparison of that ordinal count has no prose that
            // reads every field.
            H::SpellsCast {
                before_triggering_spell: true,
                from_zone: None,
                from_outside_hand: false,
                ..
            } => false,
            H::SpellsCast { exclude_source, .. } => !*exclude_source && presence_only,
            H::KeywordActionsPerformed { .. } => presence_only,
            H::Died { .. }
            | H::EnteredBattlefield(_)
            | H::Sacrificed { .. }
            | H::CountersPutOn { .. }
            | H::TokensCreated(_)
            | H::TokensCreatedMatching { .. }
            | H::TurnedFaceUp(_)
            | H::PutIntoGraveyard { .. }
            | H::CombatDamageSourcesToPlayers { .. }
            | H::CreaturesAttackedWith { .. }
            | H::MaxEnteredBattlefieldByController { .. }
            | H::LandsPlayed(_) => true,
            // The prose names the owner and zones; it reads the controller
            // only for a departure from the battlefield.
            H::MovedZones { filter, from, to } => {
                filter.controller.is_none() || (*from == Some(Zone::Battlefield) && to.is_none())
            }
            H::DamageDealtBySource
            | H::Cycled(_)
            | H::DiscardedOrCycled(_)
            | H::DealtExcessDamage(_)
            | H::CardsDrawn(_)
            | H::PlayersLostLife(_) => true,
            _ => false,
        };
        if reads_every_field
            && let Some(text) = describe_turn_history_value_comparison_prose(query, operator, right)
        {
            return Some(text);
        }
        if let Some(text) = audit_turn_history_presence_reading(query, operator, right) {
            return Some(text);
        }
        return Some(ironsmith_core::semantic_audit::structural_reading(
            &(query, operator, right), &[],
        ));
    }
    describe_turn_history_value_comparison_prose(query, operator, right)
}

/// Audit readings of history queries the ordinary prose leaves to retained
/// text: library searches, destructions and counters by a cause. Each reads
/// every field of the query plus a presence or at-least threshold.
fn audit_turn_history_presence_reading(
    query: &ironsmith_core::TurnHistoryCount,
    operator: crate::effect::ValueComparisonOperator,
    right: &Value,
) -> Option<String> {
    use crate::effect::ValueComparisonOperator::{GreaterThan, GreaterThanOrEqual};
    use ironsmith_core::TurnHistoryCount as H;
    let Value::Fixed(count) = right.unhinted() else {
        return None;
    };
    let at_least = match operator {
        GreaterThanOrEqual if *count >= 1 => *count as u32,
        GreaterThan if *count >= 0 => *count as u32 + 1,
        _ => return None,
    };
    let times = if at_least == 1 {
        String::new()
    } else {
        format!(
            " {} or more times",
            small_number_word(at_least).unwrap_or_else(|| at_least.to_string())
        )
    };
    let controlled = |filter: &ObjectFilter| {
        let subject = describe_history_filter_subject(filter, "permanent");
        let controller = match filter.controller.as_ref() {
            Some(PlayerFilter::You) => " under your control".to_string(),
            Some(other) => format!(" {} controlled", describe_history_player_subject(other)),
            None => String::new(),
        };
        format!("{}{controller}", with_indefinite_article(&subject))
    };
    match query {
        H::LibrarySearches { player, own_library_only } => Some(format!(
            "{} searched {}{times} this turn",
            describe_history_player_subject(player),
            if *own_library_only { "their library" } else { "a library" }
        )),
        H::DestroyedBy { filter, cause } => Some(format!(
            "{} was destroyed{times} this turn by {}",
            controlled(filter),
            describe_history_cause(cause)
        )),
        H::CastSpellsCounteredBy { caster, filter, cause } => {
            let mut spell_filter = filter.clone();
            spell_filter.zone = None;
            let spell = describe_spell_cast_condition_object(&spell_filter);
            let caster = describe_history_player_subject(caster);
            Some(format!(
                "{spell} {caster} cast this turn was countered{times} by {}",
                describe_history_cause(cause)
            ))
        }
        _ => None,
    }
}

fn describe_turn_history_value_comparison_prose(
    query: &ironsmith_core::TurnHistoryCount,
    operator: crate::effect::ValueComparisonOperator,
    right: &Value,
) -> Option<String> {
    use crate::effect::ValueComparisonOperator::{Equal, GreaterThan, GreaterThanOrEqual};

    if let Some((player, fragment)) = triggering_spell_ordinal_fragment(query, operator, right) {
        return Some(describe_triggering_spell_ordinal_sentence(
            &player,
            &[fragment],
        ));
    }

    let Value::Fixed(count) = right.unhinted() else {
        return None;
    };
    let count = *count;
    if matches!(query, ironsmith_core::TurnHistoryCount::DamageDealtBySource) {
        let quantity = match operator {
            GreaterThanOrEqual => format!("{count} or more"),
            GreaterThan => format!("more than {count}"),
            Equal => format!("exactly {count}"),
            _ => return None,
        };
        return Some(condition_clause(
            ConditionSubject::Source(ironsmith_core::filter_model::this_perm().to_string()),
            ConditionVerb::HasDone,
            &format!("dealt {quantity} damage this turn"),
        ));
    }
    // "Whenever you play a land, if it wasn't the first land you played this
    // turn": the just-played land is counted, so any count other than one.
    if matches!(
        query,
        ironsmith_core::TurnHistoryCount::LandsPlayed(PlayerFilter::You)
    ) && matches!(operator, crate::effect::ValueComparisonOperator::NotEqual)
        && count == 1
    {
        return Some("it wasn't the first land you played this turn".to_string());
    }
    let is_present = matches!(operator, GreaterThan) && count == 0
        || matches!(operator, GreaterThanOrEqual) && count == 1;
    let is_absent = matches!(operator, Equal) && count == 0;
    let at_least = matches!(operator, GreaterThanOrEqual) && count > 0;
    if !is_present && !is_absent && !at_least {
        return None;
    }
    let count_text = small_number_word(count.max(0) as u32).unwrap_or_else(|| count.to_string());

    let quantified_history = |singular: String, plural: String, action: &str| {
        if is_present {
            format!("{} {action} this turn", with_indefinite_article(&singular))
        } else if is_absent {
            format!("no {plural} {action} this turn")
        } else {
            format!("{count_text} or more {plural} {action} this turn")
        }
    };

    match query {
        ironsmith_core::TurnHistoryCount::CombatDamageSourcesToPlayers { player, recipients, filter } => {
            let subject = describe_history_filter_subject(filter, "creature");
            let plural = pluralize_relative_object_phrase(&subject);
            let recipients = if *recipients == PlayerFilter::Any {
                "a player".to_string()
            } else {
                describe_player_filter(recipients)
            };
            let action = format!(
                "{} controlled dealt combat damage to {recipients}",
                describe_player_filter(player)
            );
            Some(quantified_history(subject, plural, &action))
        }
        ironsmith_core::TurnHistoryCount::Died {
            filter,
            controller_surface,
        } => {
            let subject = describe_history_filter_subject(filter, "creature");
            let plural = pluralize_relative_object_phrase(&subject);
            let controller_before = if *controller_surface
                == ironsmith_core::DeathHistoryControllerSurface::ControlledThenDied
            {
                filter
                    .controller
                    .as_ref()
                    .map(|controller| format!(" {}", describe_past_controller(controller)))
                    .unwrap_or_default()
            } else {
                String::new()
            };
            let controller_after = if *controller_surface
                == ironsmith_core::DeathHistoryControllerSurface::DiedUnderControl
            {
                filter
                    .controller
                    .as_ref()
                    .map(|controller| {
                        format!(
                            " under {} control",
                            describe_possessive_player_filter(controller)
                        )
                    })
                    .unwrap_or_default()
            } else {
                String::new()
            };
            if is_present && filter.union_is_one_or_more() {
                // "if one or more creatures died this turn" (Feast of the
                // Victorious Dead): the authored presence quantifier.
                Some(format!(
                    "one or more {plural}{controller_before} died{controller_after} this turn"
                ))
            } else if is_present {
                Some(format!(
                    "{}{controller_before} died{controller_after} this turn",
                    with_indefinite_article(&subject)
                ))
            } else if is_absent {
                Some(format!(
                    "no {plural}{controller_before} died{controller_after} this turn"
                ))
            } else {
                Some(format!(
                    "{count_text} or more {plural}{controller_before} died{controller_after} this turn"
                ))
            }
        }
        ironsmith_core::TurnHistoryCount::EnteredBattlefield(filter) => {
            let subject = describe_history_filter_subject(filter, "permanent");
            let plural = pluralize_relative_object_phrase(&subject);
            let controller = filter.controller.as_ref().map(|controller| {
                format!(
                    " under {} control",
                    describe_possessive_player_filter(controller)
                )
            });
            let controller = controller.as_deref().unwrap_or("");
            let action = format!("entered the battlefield{controller}");
            Some(quantified_history(subject, plural, &action))
        }
        ironsmith_core::TurnHistoryCount::TurnedFaceUp(player) => {
            let player = describe_history_player_subject(player);
            Some(if is_present {
                format!("{player} turned a permanent face up this turn")
            } else if is_absent {
                format!("{player} didn't turn a permanent face up this turn")
            } else {
                format!("{player} turned {count_text} or more permanents face up this turn")
            })
        }
        ironsmith_core::TurnHistoryCount::TokensCreated(player) => {
            let player = describe_history_player_subject(player);
            if is_present {
                Some(format!("{player} created a token this turn"))
            } else if is_absent {
                Some(format!("{player} didn't create a token this turn"))
            } else {
                Some(format!(
                    "{player} created {count_text} or more tokens this turn"
                ))
            }
        }
        ironsmith_core::TurnHistoryCount::TokensCreatedMatching { player, filter } => {
            let player = describe_history_player_subject(player);
            let mut subject_filter = filter.clone();
            subject_filter.zone = None;
            let noun = describe_for_each_filter(&subject_filter);
            if is_present {
                Some(format!("{player} created {} this turn", with_indefinite_article(&noun)))
            } else if is_absent {
                Some(format!("{player} didn't create {} this turn", with_indefinite_article(&noun)))
            } else {
                Some(format!(
                    "{player} created {count_text} or more {} this turn",
                    pluralize_noun_phrase(&noun)
                ))
            }
        }
        ironsmith_core::TurnHistoryCount::PutIntoGraveyard { owner, from } => {
            let graveyard = format!("{} graveyard", describe_possessive_player_filter(owner));
            let origin = match from.as_slice() {
                [] => "from anywhere".to_string(),
                [Zone::Hand, Zone::Library] | [Zone::Library, Zone::Hand] => {
                    "from their hand or library".to_string()
                }
                [zone] => format!("from {}", zone.name()),
                _ => String::new(),
            };
            let origin = origin.trim();
            if is_present {
                Some(format!(
                    "a card was put into {graveyard} {origin} this turn"
                ))
            } else if is_absent {
                Some(format!(
                    "no cards were put into {graveyard} {origin} this turn"
                ))
            } else {
                Some(format!(
                    "{count_text} or more cards were put into {graveyard} {origin} this turn"
                ))
            }
        }
        // This helper's quantified prose appends "this turn". Whole-game
        // movement uses the full value/comparison renderer, which already
        // preserves both zones, the filter and "during this game".
        ironsmith_core::TurnHistoryCount::MovedZonesEver { .. } => None,
        ironsmith_core::TurnHistoryCount::MovedZones { filter, from, to } => {
            let default_subject = if *from == Some(Zone::Battlefield) {
                "permanent"
            } else {
                "card"
            };
            let subject = describe_history_filter_subject(filter, default_subject);
            let plural = pluralize_relative_object_phrase(&subject);
            let owner = filter
                .owner
                .as_ref()
                .map(describe_possessive_player_filter)
                .unwrap_or_else(|| "a player's".to_string());
            let action = match (from, to) {
                (Some(Zone::Graveyard), None) => format!("left {owner} graveyard"),
                (Some(Zone::Battlefield), Some(Zone::Hand)) => {
                    format!("was put into {owner} hand from the battlefield")
                }
                (Some(Zone::Exile), None) => "left exile".to_string(),
                // "a creature left the battlefield under your control this
                // turn" (That's Rough Buddy): the last controller is part of
                // the counted departure.
                (Some(Zone::Battlefield), None) => match filter.controller.as_ref() {
                    Some(PlayerFilter::You) => "left the battlefield under your control".to_string(),
                    _ => "left the battlefield".to_string(),
                },
                (Some(from), Some(to)) => {
                    format!("was put into {} from {}", to.name(), from.name())
                }
                (Some(from), None) => format!("left {}", from.name()),
                (None, Some(to)) => format!("was put into {}", to.name()),
                (None, None) => "changed zones".to_string(),
            };
            // "three or more creature cards were put into graveyards from
            // anywhere this turn" (Case of the Gorgon's Kiss).
            if from.is_none()
                && *to == Some(Zone::Graveyard)
                && filter.owner.is_none()
                && !is_present
                && !is_absent
            {
                return Some(format!(
                    "{count_text} or more {plural} were put into graveyards from anywhere this turn"
                ));
            }
            Some(quantified_history(subject, plural, &action))
        }
        ironsmith_core::TurnHistoryCount::Sacrificed { player: player_filter, filter } => {
            let player = describe_history_player_subject(player_filter);
            let subject = describe_history_filter_subject(filter, "permanent");
            let plural = pluralize_relative_object_phrase(&subject);
            if is_present {
                Some(format!(
                    "{} {} this turn",
                    history_subject_did(player_filter, &player, "sacrificed"),
                    with_indefinite_article(&subject)
                ))
            } else if is_absent {
                Some(format!("{player} didn't sacrifice a {subject} this turn"))
            } else {
                Some(format!(
                    "{player} sacrificed {count_text} or more {plural} this turn"
                ))
            }
        }
        ironsmith_core::TurnHistoryCount::SacrificedDistinct {
            characteristic,
            player,
            filter,
        } => {
            let player = describe_history_player_subject(player);
            let subject = describe_history_filter_subject(filter, "permanent");
            let plural = pluralize_relative_object_phrase(&subject);
            let head = characteristic.plural_phrase();
            Some(format!(
                "{count_text} or more {head} are among {plural} {player} sacrificed this turn"
            ))
        }
        ironsmith_core::TurnHistoryCount::SacrificedCardTypes { player, filter } => {
            let player = describe_history_player_subject(player);
            let subject = describe_history_filter_subject(filter, "permanent");
            let plural = pluralize_relative_object_phrase(&subject);
            Some(format!(
                "{count_text} or more card types are among {plural} {player} sacrificed this turn"
            ))
        }
        ironsmith_core::TurnHistoryCount::CountersPutOn {
            source_controller,
            counter_type,
            filter,
        } => {
            let mut subject = describe_history_filter_subject(filter, "permanent");
            // The counted permanent's controller is part of the history
            // query ("a permanent under your control", Fairgrounds
            // Trumpeter); the shared subject helper drops it.
            if source_controller.is_none()
                && let Some(controller) = filter.controller.as_ref()
            {
                subject = match controller {
                    PlayerFilter::You => format!("{subject} under your control"),
                    other => format!("{subject} {} controls", describe_player_filter(other)),
                };
            }
            let counter = counter_type
                .map(|counter_type| format!("{} counter", counter_type.description()))
                .unwrap_or_else(|| "counter".to_string());
            if let Some(player) = source_controller {
                let actor = describe_history_player_subject(player);
                // A counter-placement history reads "you've put one or more
                // +1/+1 counters on ... this turn" even at a threshold of
                // one, so the bare-presence phrasing the other histories use
                // would not be the authored surface here.
                // An untyped counter at the presence threshold is authored
                // in the simple past: "if you put a counter on a creature
                // this turn".
                if counter_type.is_none() && is_present && player == &PlayerFilter::You {
                    return Some(format!(
                        "you put a counter on {} this turn",
                        with_indefinite_article(&subject)
                    ));
                }
                let action = if player == &PlayerFilter::You {
                    "you've put".to_string()
                } else {
                    format!("{actor} has put")
                };
                let quantity = if is_absent {
                    "no".to_string()
                } else {
                    format!("{count_text} or more")
                };
                return Some(format!(
                    "{action} {quantity} {counter}s on {} this turn",
                    with_indefinite_article(&subject)
                ));
            }
            if is_present {
                Some(format!(
                    "a {counter} was put on {} this turn",
                    with_indefinite_article(&subject)
                ))
            } else if is_absent {
                Some(format!(
                    "no {counter}s were put on {} this turn",
                    with_indefinite_article(&subject)
                ))
            } else {
                Some(format!(
                    "{count_text} or more {counter}s were put on {} this turn",
                    with_indefinite_article(&subject)
                ))
            }
        }
        ironsmith_core::TurnHistoryCount::CreaturesAttackedWith {
            player,
            filter,
            this_combat,
            attacked,
        } if *this_combat || attacked.is_some() => {
            let subject = describe_history_filter_subject(filter, "creature");
            let plural = pluralize_relative_object_phrase(&subject);
            let attacked = attacked
                .as_ref()
                .map(|attacked| format!(" {}", describe_player_filter(attacked)))
                .unwrap_or_default();
            let when = if *this_combat { "this combat" } else { "this turn" };
            // "none of those creatures attacked you" (Firemane Commando): the
            // triggering player's attackers of this combat's declaration.
            let triggering_attackers = matches!(
                player,
                PlayerFilter::ControllerOf(crate::filter::ObjectRef::Tagged(tag))
                    | PlayerFilter::AliasedControllerOf(crate::filter::ObjectRef::Tagged(tag))
                    if tag.as_str() == "triggering"
            );
            if triggering_attackers && *this_combat {
                return Some(if is_absent {
                    format!("none of those {plural} attacked{attacked}")
                } else if is_present {
                    format!("one of those {plural} attacked{attacked}")
                } else {
                    format!("{count_text} or more of those {plural} attacked{attacked}")
                });
            }
            if *player == PlayerFilter::Any {
                return Some(if is_present {
                    format!("{} attacked{attacked} {when}", with_indefinite_article(&subject))
                } else if is_absent {
                    format!("no {plural} attacked{attacked} {when}")
                } else {
                    format!("{count_text} or more {plural} attacked{attacked} {when}")
                });
            }
            let player = describe_history_player_subject(player);
            Some(if is_present {
                format!(
                    "{player} attacked{attacked} with {} {when}",
                    with_indefinite_article(&subject)
                )
            } else if is_absent {
                format!(
                    "{player} didn't attack{attacked} with {} {when}",
                    with_indefinite_article(&subject)
                )
            } else {
                format!("{player} attacked{attacked} with {count_text} or more {plural} {when}")
            })
        }
        ironsmith_core::TurnHistoryCount::CreaturesAttackedWith { player, filter, .. } => {
            let player = describe_history_player_subject(player);
            let subject = describe_history_filter_subject(filter, "creature");
            let plural = pluralize_relative_object_phrase(&subject);
            if is_present {
                Some(format!(
                    "{player} attacked with {} this turn",
                    with_indefinite_article(&subject)
                ))
            } else if is_absent && matches!(player.as_str(), "a player") && subject == "creature" {
                Some("no creatures attacked this turn".to_string())
            } else if is_absent {
                Some(format!(
                    "{player} didn't attack with {} this turn",
                    with_indefinite_article(&subject)
                ))
            } else if player == "a player" {
                // The count spans every attacking player: "Three or more
                // creatures attacked this turn" (Case of the Gateway Express).
                Some(format!("{count_text} or more {plural} attacked this turn"))
            } else {
                Some(format!(
                    "{player} attacked with {count_text} or more {plural} this turn"
                ))
            }
        }
        ironsmith_core::TurnHistoryCount::PlayersAttackedThisCombat(_) => None,
        ironsmith_core::TurnHistoryCount::OpponentsAttacked(player) => {
            let player = describe_history_player_subject(player);
            if is_present {
                Some(format!("{player} attacked an opponent this turn"))
            } else if is_absent {
                Some(format!("{player} didn't attack an opponent this turn"))
            } else {
                Some(format!(
                    "{player} attacked {count_text} or more opponents this turn"
                ))
            }
        }
        ironsmith_core::TurnHistoryCount::PlayersDiscarded(player) => {
            let player = describe_history_player_subject(player);
            if is_present {
                Some(format!("{player} discarded a card this turn"))
            } else if is_absent {
                Some(format!("{player} didn't discard a card this turn"))
            } else {
                Some(format!(
                    "{count_text} or more players discarded a card this turn"
                ))
            }
        }
        ironsmith_core::TurnHistoryCount::PlayersDealtDamage(player) => {
            let player = describe_history_player_subject(player);
            if is_present {
                Some(format!("{player} was dealt damage this turn"))
            } else if is_absent {
                Some(format!("{player} wasn't dealt damage this turn"))
            } else {
                Some(format!(
                    "{count_text} or more players were dealt damage this turn"
                ))
            }
        }
        ironsmith_core::TurnHistoryCount::PlayersDealtCombatDamageBy { players, sources } => {
            let player = describe_history_player_subject(players);
            let source = describe_history_filter_subject(sources, "creature");
            if is_present {
                Some(format!(
                    "{player} was dealt combat damage by {} this turn",
                    with_indefinite_article(&source)
                ))
            } else {
                None
            }
        }
        ironsmith_core::TurnHistoryCount::DiscardedOrCycled(player) => {
            let player = describe_history_player_subject(player);
            if is_present {
                Some(format!("{player} discarded or cycled a card this turn"))
            } else if is_absent {
                Some(format!("{player} didn't discard or cycle a card this turn"))
            } else {
                Some(format!(
                    "{player} discarded or cycled {count_text} or more cards this turn"
                ))
            }
        }
        ironsmith_core::TurnHistoryCount::KeywordActionsPerformed { player, actions } => {
            let player = describe_history_player_subject(player);
            let actions = actions
                .iter()
                .map(|action| match action {
                    ironsmith_core::KeywordActionKind::Scry => "scried".to_string(),
                    ironsmith_core::KeywordActionKind::Surveil => "surveilled".to_string(),
                    ironsmith_core::KeywordActionKind::FaceDilemma => {
                        "faced a dilemma".to_string()
                    }
                    other => format!("performed {}", other.infinitive()),
                })
                .collect::<Vec<_>>()
                .join(" or ");
            if is_absent {
                Some(format!("{player} haven't {actions} this turn"))
            } else {
                Some(format!("{player}'ve {actions} this turn"))
            }
        }
        ironsmith_core::TurnHistoryCount::CountersRemovedFrom {
            counter_type,
            filter,
        } => {
            let subject = describe_history_filter_subject(filter, "permanent");
            let counter = counter_type
                .map(|kind| format!("{} counter", kind.description()))
                .unwrap_or_else(|| "counter".to_string());
            if is_absent {
                Some(format!(
                    "no {counter} was removed from {} this turn",
                    with_indefinite_article(&subject)
                ))
            } else {
                Some(format!(
                    "{} was removed from {} this turn",
                    with_indefinite_article(&counter),
                    with_indefinite_article(&subject)
                ))
            }
        }
        ironsmith_core::TurnHistoryCount::Cycled(player) => {
            let player = describe_history_player_subject(player);
            if is_present {
                Some(format!("{player} cycled a card this turn"))
            } else if is_absent {
                Some(format!("{player} didn't cycle a card this turn"))
            } else {
                Some(format!(
                    "{player} cycled {count_text} or more cards this turn"
                ))
            }
        }
        ironsmith_core::TurnHistoryCount::DealtExcessDamage(filter) => {
            // The history matches the damage-time snapshot, so the controller
            // is the one at that time: "a creature or planeswalker an opponent
            // controlled was dealt excess damage this turn" (Rith).
            let described =
                ironsmith_core::filter_model::with_past_tense_control(|| filter.description());
            let subject = with_indefinite_article(&described);
            if is_present {
                Some(format!("{subject} was dealt excess damage this turn"))
            } else if is_absent {
                Some(format!("no {described} was dealt excess damage this turn"))
            } else {
                Some(format!(
                    "{subject} was dealt excess damage {count_text} or more times this turn"
                ))
            }
        }
        ironsmith_core::TurnHistoryCount::PlayerCountersRemoved { player, .. } => {
            let player = describe_history_player_subject(player);
            if is_present {
                Some(format!("{player} paid or lost energy this turn"))
            } else if is_absent {
                Some(format!("{player} didn't pay or lose energy this turn"))
            } else {
                Some(format!(
                    "{player} paid or lost {count_text} or more energy this turn"
                ))
            }
        }
        ironsmith_core::TurnHistoryCount::LandsPlayed(player) => {
            let player = describe_history_player_subject(player);
            if is_present {
                Some(format!("{player} played a land this turn"))
            } else if is_absent {
                Some(format!("{player} didn't play a land this turn"))
            } else {
                Some(format!(
                    "{player} played {count_text} or more lands this turn"
                ))
            }
        }
        ironsmith_core::TurnHistoryCount::CardsDrawn(player) => {
            let player = describe_history_player_subject(player);
            if is_present {
                Some(format!("{player} drew a card this turn"))
            } else if is_absent {
                Some(format!("{player} didn't draw a card this turn"))
            } else {
                Some(format!(
                    "{player} drew {count_text} or more cards this turn"
                ))
            }
        }
        ironsmith_core::TurnHistoryCount::PlayersLostLife(player) => {
            let player = describe_history_player_subject(player);
            if is_present {
                Some(format!("{player} lost life this turn"))
            } else if is_absent {
                Some(format!("{player} didn't lose life this turn"))
            } else {
                Some(format!("{count_text} or more players lost life this turn"))
            }
        }
        ironsmith_core::TurnHistoryCount::SpellsCast {
            player,
            filter,
            from_zone,
            from_outside_hand,
            exclude_source: _,
            before_triggering_spell,
        } => {
            if *before_triggering_spell {
                return None;
            }
            let player = describe_history_player_subject(player);
            let spell = describe_spell_cast_condition_object(filter);
            let origin = if let Some(zone) = from_zone {
                format!(" from {zone}")
            } else if *from_outside_hand {
                " from anywhere other than their hand".to_string()
            } else {
                String::new()
            };
            if is_present {
                Some(format!("{player} cast {spell}{origin} this turn"))
            } else {
                None
            }
        }
        // "an opponent had two or more creatures enter the battlefield
        // under their control this turn" (Lavaball Trap).
        ironsmith_core::TurnHistoryCount::MaxEnteredBattlefieldByController { player, filter } => {
            let player = describe_history_player_subject(player);
            let subject = describe_history_filter_subject(filter, "permanent");
            let objects = if is_present {
                with_indefinite_article(&subject)
            } else if is_absent {
                format!("no {}", pluralize_relative_object_phrase(&subject))
            } else {
                format!("{count_text} or more {}", pluralize_relative_object_phrase(&subject))
            };
            Some(format!(
                "{player} had {objects} enter the battlefield under their control this turn"
            ))
        }
        ironsmith_core::TurnHistoryCount::LibrarySearches { .. }
        | ironsmith_core::TurnHistoryCount::DestroyedBy { .. }
        | ironsmith_core::TurnHistoryCount::CastSpellsCounteredBy { .. }
        | ironsmith_core::TurnHistoryCount::Descended(_)
        | ironsmith_core::TurnHistoryCount::UntappedLandsAtTurnStart(_)
        | ironsmith_core::TurnHistoryCount::DamageDealtToSource
        | ironsmith_core::TurnHistoryCount::DamageDealtBySource
        | ironsmith_core::TurnHistoryCount::ColorsAmongPermanentsAndSpellsCast(_)
        | ironsmith_core::TurnHistoryCount::DiedTotalPower(_) => None,
    }
}

/// "if three or more cards were put into your graveyard from anywhere other
/// than the battlefield this turn" (Dimir Strandcatcher): lowered as every
/// arrival minus the battlefield arrivals of the same card filter.
fn describe_nonbattlefield_graveyard_arrival_threshold(condition: &Condition) -> Option<String> {
    use ironsmith_core::TurnHistoryCount as H;
    let Condition::ValueComparison {
        left,
        operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
        right,
    } = condition
    else {
        return None;
    };
    let Value::Fixed(threshold) = right.unhinted() else {
        return None;
    };
    let Value::Add(all, excluded) = left.unhinted() else {
        return None;
    };
    let Value::TurnHistoryCount(H::MovedZones {
        filter: all_filter,
        from: None,
        to: Some(Zone::Graveyard),
    }) = all.unhinted()
    else {
        return None;
    };
    let Value::Scaled(excluded, -1) = excluded.unhinted() else {
        return None;
    };
    let Value::TurnHistoryCount(H::MovedZones {
        filter: excluded_filter,
        from: Some(Zone::Battlefield),
        to: Some(Zone::Graveyard),
    }) = excluded.unhinted()
    else {
        return None;
    };
    if all_filter != excluded_filter {
        return None;
    }
    let mut bare = all_filter.clone();
    bare.owner = None;
    bare.set_explicit_card_noun(false);
    if bare != ObjectFilter::default() || all_filter.owner != Some(PlayerFilter::You) {
        return None;
    }
    let count = number_word(*threshold).unwrap_or_else(|| threshold.to_string());
    Some(format!(
        "{count} or more cards were put into your graveyard from anywhere other than the battlefield this turn"
    ))
}

fn describe_instant_sorcery_graveyard_threshold(condition: &Condition) -> Option<String> {
    let (filter, threshold) = match condition {
        Condition::CountComparison {
            count: crate::static_abilities::AnthemCountExpression::MatchingFilter(filter),
            comparison: crate::effect::Comparison::GreaterThanOrEqual(threshold),
            ..
        } => (filter, *threshold),
        Condition::ValueComparison {
            left,
            operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
            right,
        } => {
            let (Value::Count(filter), Value::Fixed(threshold)) =
                (left.unhinted(), right.unhinted())
            else {
                return None;
            };
            (filter, *threshold)
        }
        _ => return None,
    };

    let expected_filter = ObjectFilter::default()
        .in_zone(Zone::Graveyard)
        .owned_by(PlayerFilter::You)
        .with_type(CardType::Instant)
        .with_type(CardType::Sorcery);
    if *filter != expected_filter {
        return None;
    }

    let threshold = number_word(threshold).unwrap_or_else(|| threshold.to_string());
    Some(format!(
        "there are {threshold} or more instant and/or sorcery cards in your graveyard"
    ))
}

fn describe_each_global_greatest_power_control_condition(
    condition: &Condition,
) -> Option<&'static str> {
    let Condition::ValueComparison {
        left: Value::Count(controlled),
        operator: crate::effect::ValueComparisonOperator::Equal,
        right: Value::Count(global),
    } = condition
    else {
        return None;
    };

    let global_creatures = ObjectFilter::creature().in_zone(Zone::Battlefield);
    let mut expected_global = global_creatures.clone();
    expected_global.power = Some(crate::filter::Comparison::EqualExpr(Box::new(
        Value::GreatestPower(global_creatures),
    )));
    let expected_controlled = expected_global.clone().controlled_by(PlayerFilter::You);

    (*global == expected_global && *controlled == expected_controlled)
        .then_some("you control each creature on the battlefield with the greatest power")
}

fn describe_a_global_greatest_power_control_condition(
    condition: &Condition,
) -> Option<&'static str> {
    let Condition::PlayerControls {
        player: PlayerFilter::You,
        filter,
    } = condition
    else {
        return None;
    };

    let global_creatures = ObjectFilter::creature().in_zone(Zone::Battlefield);
    let mut expected_controlled = global_creatures.clone().controlled_by(PlayerFilter::You);
    expected_controlled.power = Some(crate::filter::Comparison::EqualExpr(Box::new(
        Value::GreatestPower(global_creatures),
    )));

    (*filter == expected_controlled).then_some(
        "you control a creature with the greatest power among creatures on the battlefield",
    )
}

/// "you control Equipment named Helm of Kaldra, Sword of Kaldra, and Shield
/// of Kaldra" (Helm of Kaldra): a conjunction of three or more controls
/// conditions over one object noun that differ only in the required name.
fn describe_named_list_control_condition(condition: &Condition) -> Option<String> {
    fn leaves<'a>(condition: &'a Condition, out: &mut Vec<(&'a PlayerFilter, &'a ObjectFilter)>) -> bool {
        match condition {
            Condition::And(left, right) => leaves(left, out) && leaves(right, out),
            Condition::PlayerControls { player, filter } if filter.name.is_some() => {
                out.push((player, filter));
                true
            }
            _ => false,
        }
    }
    let mut found = Vec::new();
    // Two names read "creatures named Mine Worker and Tower Worker".
    if !leaves(condition, &mut found) || found.len() < 2 {
        return None;
    }
    let (player, first) = found[0];
    let base_of = |filter: &ObjectFilter| {
        let mut base = filter.clone();
        base.name = None;
        base.name_surface = Default::default();
        base
    };
    let base = base_of(first);
    if found
        .iter()
        .any(|(other_player, filter)| *other_player != player || base_of(*filter) != base)
    {
        return None;
    }
    let mut noun_filter = base.clone();
    noun_filter.controller = None;
    noun_filter.zone = None;
    let noun = noun_filter.description();
    let noun = strip_indefinite_article(&noun).trim().to_string();
    if noun.contains(' ') {
        return None;
    }
    let noun = if noun == "Equipment" { noun } else { pluralize_noun_phrase(&noun) };
    let names = found
        .iter()
        .map(|(_, filter)| {
            filter
                .name_surface()
                .map(str::to_string)
                .unwrap_or_else(|| title_case_card_name_fragment(filter.name.as_deref().unwrap_or("")))
        })
        .collect::<Vec<_>>();
    let (last, init) = names.split_last()?;
    let subject = describe_player_filter(player);
    if let [only] = init {
        return Some(format!(
            "{} {} {noun} named {only} and {last}",
            subject,
            player_verb(&subject, "control", "controls"),
        ));
    }
    Some(format!(
        "{} {} {noun} named {}, and {last}",
        subject,
        player_verb(&subject, "control", "controls"),
        init.join(", ")
    ))
}

/// "you control an Employee, a Performer, and a Robot" (Done for the Day):
/// a conjunction of three or more controls conditions for one player, each
/// requiring a bare single subtype, names every required subtype once.
fn describe_subtype_list_control_condition(condition: &Condition) -> Option<String> {
    fn leaves<'a>(
        condition: &'a Condition,
        out: &mut Vec<(&'a PlayerFilter, &'a ObjectFilter)>,
    ) -> bool {
        match condition {
            Condition::And(left, right) => leaves(left, out) && leaves(right, out),
            Condition::PlayerControls { player, filter } if filter.subtypes.len() == 1 => {
                out.push((player, filter));
                true
            }
            _ => false,
        }
    }
    let mut found = Vec::new();
    if !leaves(condition, &mut found) || found.len() < 3 {
        return None;
    }
    let (player, _) = found[0];
    let mut subtypes = Vec::with_capacity(found.len());
    for (other_player, filter) in &found {
        if *other_player != player {
            return None;
        }
        let mut bare = (*filter).clone();
        let subtype = bare.subtypes.pop()?;
        if bare.zone == Some(Zone::Battlefield) {
            bare.zone = None;
        }
        if bare.controller.as_ref() == Some(player) {
            bare.controller = None;
        }
        bare.union_surface = ObjectFilter::default().union_surface;
        if bare != ObjectFilter::default() {
            return None;
        }
        subtypes.push(with_indefinite_article(&subtype.to_string()));
    }
    let (last, init) = subtypes.split_last()?;
    let subject = describe_player_filter(player);
    Some(format!(
        "{} {} {}, and {last}",
        subject,
        player_verb(&subject, "control", "controls"),
        init.join(", ")
    ))
}

fn describe_two_named_creatures_control_condition(
    left: &Condition,
    right: &Condition,
) -> Option<String> {
    fn named_creature(condition: &Condition) -> Option<(&PlayerFilter, &str, &'static str)> {
        let Condition::PlayerControls { player, filter } = condition else {
            return None;
        };
        let name = filter.name.as_deref()?;
        let mut base = filter.clone();
        base.name = None;
        [
            (ObjectFilter::creature(), "creatures"),
            (ObjectFilter::artifact(), "artifacts"),
        ]
        .into_iter()
        .find(|(expected, _)| base == expected.clone().controlled_by(player.clone()))
        .map(|(_, noun)| (player, name, noun))
    }

    let (left_player, left_name, left_noun) = named_creature(left)?;
    let (right_player, right_name, right_noun) = named_creature(right)?;
    if left_player != right_player
        || left_noun != right_noun
        || left_name.eq_ignore_ascii_case(right_name)
    {
        return None;
    }
    let subject = describe_player_filter(left_player);
    Some(format!(
        "{} {} {left_noun} named {} and {}",
        subject,
        player_verb(&subject, "control", "controls"),
        title_case_card_name_fragment(left_name),
        title_case_card_name_fragment(right_name)
    ))
}

/// "you cast it from your hand" / "you didn't cast it from your hand".
fn describe_cast_from_zone(
    origin: &ironsmith_core::value_model::CastOriginCondition,
    negated: bool,
) -> String {
    let action = match (origin.by_you, origin.triggering_object, negated) {
        (true, _, false) => "you cast it",
        (true, _, true) => "you didn't cast it",
        (false, true, false) => "it was cast",
        (false, true, true) => "it wasn't cast",
        (false, false, false) => "this spell was cast",
        (false, false, true) => "this spell wasn't cast",
    };
    let location = if origin.your_zone {
        format!("your {}", origin.zone)
    } else {
        match origin.zone {
            Zone::Hand | Zone::Library | Zone::Graveyard => format!("a {}", origin.zone),
            Zone::Command => "the command zone".to_string(),
            zone => zone.to_string(),
        }
    };
    let outside = if origin.outside_zone { "anywhere other than " } else { "" };
    format!("{action} from {outside}{location}")
}

fn describe_turn_history_condition(condition: &ironsmith_core::TurnHistoryCondition) -> String {
    use ironsmith_core::TurnHistoryCondition;

    match condition {
        TurnHistoryCondition::SpellsCastLastTurnAtLeast(count) => {
            let count = small_number_word(*count).unwrap_or_else(|| count.to_string());
            format!("a player cast {count} or more spells last turn")
        }
        TurnHistoryCondition::SourceCrewedByAtLeast { count, filter } => {
            let crew = with_indefinite_article(filter.describe().without_article());
            if *count == 1 {
                format!("{crew} crewed it this turn")
            } else {
                let count = small_number_word(*count).unwrap_or_else(|| count.to_string());
                format!(
                    "at least {count} {} crewed it this turn",
                    pluralize_noun_phrase(filter.describe().without_article())
                )
            }
        }
        TurnHistoryCondition::SourceWasCast { surface } => {
            format!("{} was cast", surface.display_text())
        }
        TurnHistoryCondition::SourceWasCastByController { surface } => {
            format!("you cast {}", surface.display_text())
        }
        TurnHistoryCondition::SourceWasKicked { surface } => {
            format!("{} was kicked", surface.display_text())
        }
        TurnHistoryCondition::SourceEnteredBattlefieldThisTurn { surface } => {
            format!("{} entered this turn", surface.display_text())
        }
        TurnHistoryCondition::ObjectAttackedDuringControllersLastTurn(filter)
            if filter.source =>
        {
            "it attacked during your last turn".to_string()
        }
        TurnHistoryCondition::ObjectAttackedDuringControllersLastTurn(filter) => {
            format!(
                "{} attacked during its controller's last turn",
                filter.description()
            )
        }
        TurnHistoryCondition::SourceAttackedThisTurn { surface } => {
            format!("{} attacked this turn", surface.display_text())
        }
        TurnHistoryCondition::TriggeringObjectEnlistedThisCombat => {
            "it enlisted a creature this combat".to_string()
        }
        TurnHistoryCondition::TriggeringObjectWasCast => condition_clause(ConditionSubject::It, ConditionVerb::Was, "cast"),
        TurnHistoryCondition::TriggeringObjectWasCastByController => "you cast it".to_string(),
        TurnHistoryCondition::CastFromZone(origin) => describe_cast_from_zone(origin, false),
        TurnHistoryCondition::TriggeringObjectWasCastFromZone(zone) => {
            format!("it was cast from your {zone}")
        }
        TurnHistoryCondition::TriggeringObjectPaidCustomKeyword(name) => {
            format!("it was cast using \"{name}\"")
        }
        TurnHistoryCondition::SourceEnteredFromZoneThisTurn(zone) => {
            format!("it entered from a {zone} this turn")
        }
        TurnHistoryCondition::SourceWasCastFromZoneThisTurn(zone) => {
            format!("it was cast from a {zone} this turn")
        }
        TurnHistoryCondition::TriggeringObjectPaidLabel(label) => {
            format!("it was cast for its {} cost", label.display_label().to_ascii_lowercase())
        }
        TurnHistoryCondition::SourceWasNamedActionObjectThisTurn(label) => {
            format!("it was {}", ironsmith_core::keyword_forms::derive_participle(label))
        }
        TurnHistoryCondition::TriggeringObjectEnteredFromZone(zone) => {
            format!("it entered from your {zone}")
        }
        TurnHistoryCondition::PlayerPlayedLandThisTurn(player) => {
            format!("{} played a land this turn", describe_player_filter(player))
        }
        TurnHistoryCondition::PlayerActivatedLoyaltyAbilityThisTurn(player) => {
            if *player == PlayerFilter::You {
                "you've activated a loyalty ability this turn".to_string()
            } else {
                format!(
                    "{} activated a loyalty ability this turn",
                    describe_player_filter(player)
                )
            }
        }
        TurnHistoryCondition::TriggeringObjectDied => "it died".to_string(),
        TurnHistoryCondition::PlayerPlayedCardFromZoneThisTurn { player, zone } => format!(
            "{} played a card from {} this turn",
            describe_player_filter(player),
            zone
        ),
        TurnHistoryCondition::PlayerCastSpellFromZoneThisTurn { player, zone } => {
            let subject = describe_history_player_subject(player);
            let subject_and_auxiliary = if *player == PlayerFilter::You {
                "you've".to_string()
            } else {
                format!("{} {}", subject, player_verb(&subject, "have", "has"))
            };
            format!(
                "{subject_and_auxiliary} cast a spell from {} this turn",
                describe_indefinite_history_zone(zone)
            )
        }
        TurnHistoryCondition::PlayerActivatedAbilityOfCardInZoneThisTurn { player, zone } => {
            format!(
                "{} activated an ability of a card in {} this turn",
                describe_history_player_subject(player),
                describe_indefinite_history_zone(zone)
            )
        }
        TurnHistoryCondition::PlayerVisitedAttractionThisTurn(player) => {
            let subject = describe_history_player_subject(player);
            if *player == PlayerFilter::You {
                "you've visited an Attraction this turn".to_string()
            } else {
                format!(
                    "{} {} visited an Attraction this turn",
                    subject,
                    player_verb(&subject, "have", "has")
                )
            }
        }
        TurnHistoryCondition::TriggeringPlayerAttackedControllerLastTurn => {
            "that player attacked you during their last turn".to_string()
        }
        TurnHistoryCondition::OpponentAttackedControllerDuringTheirLastTurn => {
            "a player attacked you during their last turn".to_string()
        }
        TurnHistoryCondition::ActivePlayerAttackedControllerThisTurn => {
            "they attacked you that turn".to_string()
        }
        TurnHistoryCondition::PlayerLostLifeLastTurn(player) => {
            format!("{} lost life last turn", describe_player_filter(player))
        }
        TurnHistoryCondition::PlayerWasDealtNoncombatDamageLastTurn(player) => {
            format!(
                "{} was dealt noncombat damage last turn",
                describe_player_filter(player)
            )
        }
        TurnHistoryCondition::PlayerHasBegunExtraTurnThisGame(player) => {
            if *player == PlayerFilter::You {
                "you've begun an extra turn this game".to_string()
            } else {
                format!(
                    "{} has begun an extra turn this game",
                    describe_player_filter(player)
                )
            }
        }
        TurnHistoryCondition::PlayerWasDealtCombatDamageSinceTheirLastTurn(player) => {
            if *player == PlayerFilter::You {
                "you've been dealt combat damage since your last turn".to_string()
            } else {
                format!(
                    "{} has been dealt combat damage since their last turn",
                    describe_player_filter(player)
                )
            }
        }
        TurnHistoryCondition::TriggeringPlayersTurn { definite_player } => {
            if *definite_player {
                "it's that player's turn".to_string()
            } else {
                "it's their turn".to_string()
            }
        }
        TurnHistoryCondition::ControllerTeamGainedLifeThisTurn => {
            "your team gained life this turn".to_string()
        }
        TurnHistoryCondition::TriggeringObjectsNoneWereCastOrNoManaSpent => {
            "none of them were cast or no mana was spent to cast them".to_string()
        }
        TurnHistoryCondition::ManaFromSourceSpentOnTriggeringAction { source_filter } => {
            format!(
                "mana from {} was spent to cast it or activate it",
                source_filter.description()
            )
        }
        TurnHistoryCondition::AllPlayersLifeAtMost(amount) => {
            format!("each player has {amount} or less life")
        }
        TurnHistoryCondition::AnotherOpponentControlsPotentialTarget { filter } => {
            let object = pluralize_noun_phrase(filter.describe().without_article());
            format!("another opponent controls one or more {object} that spell could target")
        }
        TurnHistoryCondition::TriggeringAttackerBlockers {
            required,
            required_count,
            prohibited,
        } => {
            // "at least one other creature": the count is the determiner.
            let required_object = required
                .describe()
                .with_exclusion_word(ironsmith_core::filter_model::FilterExclusionWord::Other);
            let prohibited_object =
                pluralize_noun_phrase(prohibited.describe().without_article());
            let count = if *required_count == 1 {
                "at least one".to_string()
            } else {
                format!("at least {required_count}")
            };
            format!(
                "{count} {required_object} is blocking that creature and no {prohibited_object} are blocking that creature"
            )
        }
        TurnHistoryCondition::TriggeringAbilityIsManaAbility => "it is a mana ability".to_string(),
        TurnHistoryCondition::TriggeringManaIncludesSourceChosenColor => {
            "that mana is of the chosen color".to_string()
        }
        TurnHistoryCondition::TriggeringManaIncludesSymbol(symbol) => {
            format!("that mana includes {}", describe_mana_symbol(*symbol))
        }
        TurnHistoryCondition::TaggedObjectSharesColorWithTriggeringMana {
            subject,
            producer,
            ..
        } => format!("{subject} shares a color with the mana {producer} produced"),
        TurnHistoryCondition::TriggeringSacrificePaidEmergeCost => {
            "casting a spell with emerge".to_string()
        }
        TurnHistoryCondition::TriggeringPlayerWasAttackedThisTurnBy { attackers } => {
            let attacker =
                ironsmith_core::filter_model::with_past_tense_control(|| attackers.description());
            format!("they were attacked this turn by {attacker}")
        }
    }
}

fn describe_behold_or_controlled_subtype_condition(
    left: &Condition,
    right: &Condition,
) -> Option<String> {
    fn pair<'a>(
        paid: &'a Condition,
        controlled: &'a Condition,
    ) -> Option<&'a crate::types::Subtype> {
        let Condition::ThisSpellPaidLabel(label) = paid else {
            return None;
        };
        let filter = match controlled {
            Condition::PlayerControls {
                player: PlayerFilter::You,
                filter,
            }
            | Condition::YouControl(filter) => filter,
            _ => return None,
        };
        let [subtype] = filter.subtypes.as_slice() else {
            return None;
        };
        let mut expected = ObjectFilter::default();
        expected.subtypes.push(*subtype);
        if label == &crate::cost::OptionalCostRef::reveal_from_hand_subtype(*subtype) {
            expected.set_as_you_cast_this_turn_surface(true);
            return (filter == &expected).then_some(subtype);
        }
        if label.kind != crate::cost::OptionalCostKind::Behold {
            return None;
        }
        if filter != &expected
            || label.discriminator.as_deref().is_some_and(|label_subtype| {
                !label_subtype.eq_ignore_ascii_case(&subtype.to_string())
            })
        {
            return None;
        }
        Some(subtype)
    }

    let subtype = pair(left, right).or_else(|| pair(right, left))?;
    let subtype = subtype.to_string();
    Some(format!(
        "you revealed a {subtype} card or controlled a {subtype} as you cast this spell"
    ))
}

fn describe_negated_tagged_object_identity_disjunction(condition: &Condition) -> Option<String> {
    fn identity_branch(condition: &Condition) -> Option<(&TagKey, &ObjectFilter, String)> {
        let Condition::TaggedObjectMatches(tag, filter) = condition else {
            return None;
        };
        if !is_implicit_reference_tag(tag.as_str()) {
            return None;
        }
        let is_single_identity = matches!(
            (filter.card_types.as_slice(), filter.subtypes.as_slice()),
            ([_], []) | ([], [_])
        );
        if !is_single_identity {
            return None;
        }
        let mut remainder = filter.clone();
        remainder.card_types.clear();
        remainder.subtypes.clear();
        if remainder.zone == Some(Zone::Battlefield) {
            remainder.zone = None;
        }
        if remainder != ObjectFilter::default() {
            return None;
        }
        Some((tag, filter, filter.description()))
    }

    let Condition::Or(left, right) = condition else {
        return None;
    };
    let (left_tag, left_filter, left_description) = identity_branch(left)?;
    let (right_tag, right_filter, right_description) = identity_branch(right)?;
    if left_tag != right_tag {
        return None;
    }

    let subject = match (
        left_filter.demonstrative_antecedent_surface(),
        right_filter.demonstrative_antecedent_surface(),
    ) {
        (Some(left), Some(right)) if left == right => left.phrase(),
        _ => "it",
    };
    Some(format!(
        "{subject} isn't {} or {}",
        ensure_indefinite_article(&left_description),
        strip_leading_article(&right_description)
    ))
}

fn exact_attachment_state_reference(
    reference_tag: &TagKey,
    filter: &ObjectFilter,
) -> Option<Vec<&'static str>> {
    fn state(filter: &ObjectFilter) -> Option<&'static str> {
        let [constraint] = filter.tagged_constraints.as_slice() else {
            return None;
        };
        if constraint.relation != crate::filter::TaggedOpbjectRelation::IsTaggedObject {
            return None;
        }
        let state = match constraint.tag.as_str() {
            "enchanted" => "enchanted",
            "equipped" => "equipped",
            _ => return None,
        };
        let mut remainder = filter.clone();
        remainder.tagged_constraints.clear();
        (remainder == ObjectFilter::default()).then_some(state)
    }

    if filter.any_of.is_empty() {
        let state = state(filter)?;
        return (reference_tag.as_str() == state).then_some(vec![state]);
    }
    let mut outer = filter.clone();
    let branches = std::mem::take(&mut outer.any_of);
    if outer != ObjectFilter::default() || branches.len() != 2 {
        return None;
    }
    let states = branches.iter().map(state).collect::<Option<Vec<_>>>()?;
    (states.contains(&"enchanted") && states.contains(&"equipped")).then_some(states)
}

/// Render the attachment relation from the source's side, as in Springheart
/// Nantuko's "if this permanent is attached to a creature you control".
///
/// The attachment tag names the object this permanent is attached to, so the
/// filter is a predicate over that object. The bare attached-object describers
/// above already claim the characteristic surfaces ("enchanted creature is a
/// Wolf"); what reaches here is a qualified object the authored text can only
/// have named through the relation itself.
fn describe_source_attachment_target_condition(
    tag: &TagKey,
    filter: &ObjectFilter,
) -> Option<String> {
    if !matches!(tag.as_str(), "equipped" | "enchanted") {
        return None;
    }
    // Only a controller- or owner-qualified object names the relation rather
    // than a characteristic of the attached object.
    if filter.controller.is_none() && filter.owner.is_none() {
        return None;
    }
    let mut bare = filter.clone();
    bare.controller = None;
    bare.owner = None;
    bare.card_types.clear();
    bare.subtypes.clear();
    bare.zone = None;
    if bare != ObjectFilter::default() {
        return None;
    }
    Some(condition_clause(
        ConditionSubject::Source(ironsmith_core::filter_model::this_perm().to_string()),
        ConditionVerb::Is,
        &format!("attached to {}", ensure_indefinite_article(&filter.description())),
    ))
}

fn describe_attachment_state_disjunction(condition: &Condition) -> Option<String> {
    fn branch(condition: &Condition) -> Option<(bool, &TagKey, &'static str)> {
        let (past, tag, filter) = match condition {
            Condition::TaggedObjectMatches(tag, filter) => (false, tag, filter),
            Condition::TaggedObjectMatchedLastKnown(tag, filter) => (true, tag, filter),
            _ => return None,
        };
        if !matches!(tag.as_str(), "enchanted" | "equipped" | "fortified") {
            return None;
        }
        let [constraint] = filter.tagged_constraints.as_slice() else {
            return None;
        };
        if constraint.relation != crate::filter::TaggedOpbjectRelation::IsTaggedObject {
            return None;
        }
        let state = match constraint.tag.as_str() {
            "enchanted" => "enchanted",
            "equipped" => "equipped",
            _ => return None,
        };
        let mut remainder = filter.clone();
        remainder.tagged_constraints.clear();
        (remainder == ObjectFilter::default()).then_some((past, tag, state))
    }

    let Condition::Or(left, right) = condition else {
        return None;
    };
    let (left_past, left_tag, left_state) = branch(left)?;
    let (right_past, right_tag, right_state) = branch(right)?;
    if left_tag != right_tag
        || left_state == right_state
        || ![left_state, right_state].contains(&"enchanted")
        || ![left_state, right_state].contains(&"equipped")
    {
        return None;
    }
    let subject = if left_past || right_past {
        "it was"
    } else {
        "it's"
    };
    Some(format!("{subject} {left_state} or {right_state}"))
}

pub(in crate::compiled_text) fn attachment_state_disjunction_reference_tag(
    condition: &Condition,
) -> Option<&TagKey> {
    let Condition::Or(left, right) = condition else {
        return None;
    };
    fn exact_branch(condition: &Condition) -> Option<(&TagKey, &str)> {
        let (tag, filter) = match condition {
            Condition::TaggedObjectMatches(tag, filter)
            | Condition::TaggedObjectMatchedLastKnown(tag, filter) => (tag, filter),
            _ => return None,
        };
        if !matches!(tag.as_str(), "enchanted" | "equipped" | "fortified") {
            return None;
        }
        let [constraint] = filter.tagged_constraints.as_slice() else {
            return None;
        };
        if constraint.relation != crate::filter::TaggedOpbjectRelation::IsTaggedObject
            || !matches!(constraint.tag.as_str(), "enchanted" | "equipped" | "fortified")
        {
            return None;
        }
        let mut remainder = filter.clone();
        remainder.tagged_constraints.clear();
        (remainder == ObjectFilter::default()).then_some((tag, constraint.tag.as_str()))
    }
    let (left_tag, left_state) = exact_branch(left)?;
    let (right_tag, right_state) = exact_branch(right)?;
    (left_tag == right_tag && left_state != right_state).then_some(left_tag)
}

/// Render alternatives only when every leaf describes the same source object.
pub(crate) fn source_status_alternatives(condition: &Condition) -> Option<String> {
    match condition {
        Condition::SourceIsEnchanted => Some("enchanted".into()),
        Condition::SourceIsEquipped => Some("equipped".into()),
        Condition::SourceIsTapped => Some("tapped".into()),
        Condition::SourceIsUntapped => Some("untapped".into()),
        Condition::SourceIsAttacking => Some("attacking".into()),
        Condition::SourceIsMonstrous => Some("monstrous".into()),
        Condition::Or(left, right) => Some(format!(
            "{} or {}",
            source_status_alternatives(left)?,
            source_status_alternatives(right)?
        )),
        _ => None,
    }
}

/// A local coin receipt compared with a fixed count reads as the authored
/// flip outcome ("you win two or more flips", "both coins come up heads").
fn describe_coin_result_comparison(
    left: &Value,
    operator: crate::effect::ValueComparisonOperator,
    right: &Value,
) -> Option<String> {
    describe_coin_result_comparison_for(left, operator, right, "you")
}

/// The coin comparison with its flipper named by `actor` ("you", "they").
pub(crate) fn describe_coin_result_comparison_for(
    left: &Value,
    operator: crate::effect::ValueComparisonOperator,
    right: &Value,
    actor: &str,
) -> Option<String> {
    use crate::effect::{EffectMetric, ValueComparisonOperator::*};
    let metric_of = |value: &Value| match value.unhinted() {
        Value::PriorEffectMetric { query, .. } | Value::PendingPriorEffectMetric(query)
            if query.filter.is_none() =>
        {
            Some(query.metric)
        }
        _ => None,
    };
    let metric = metric_of(left)?;
    if metric == EffectMetric::CoinFlipsWon
        && operator == Equal
        && metric_of(right) == Some(EffectMetric::CoinFlipsTotal)
    {
        return Some(format!("{actor} win all the flips"));
    }
    let Value::Fixed(count) = right.unhinted() else {
        return None;
    };
    let count = u32::try_from(*count).ok()?;
    let word = small_number_word(count).unwrap_or_else(|| count.to_string());
    match (metric, operator) {
        (EffectMetric::CoinFlipsWon, GreaterThan) if count == 0 => {
            Some(format!("{actor} win the flip"))
        }
        (EffectMetric::CoinFlipsLost, GreaterThan) if count == 0 => {
            Some(format!("{actor} lose the flip"))
        }
        (EffectMetric::CoinFlipsWon, GreaterThanOrEqual) => {
            Some(format!("{actor} win {word} or more flips"))
        }
        (EffectMetric::CoinFlipsWon, Equal) => Some(format!("{actor} won {word} flips this way")),
        (EffectMetric::CoinHeads, Equal) if count == 2 => {
            Some("both coins come up heads".to_string())
        }
        (EffectMetric::CoinTails, Equal) if count == 2 => {
            Some("both coins come up tails".to_string())
        }
        _ => None,
    }
}

/// The possessive of an implicitly referenced object: the triggering stack
/// object's kind when its trigger fixes one ("that spell's mana value",
/// Prismari Pianist), otherwise "that object's".
fn triggering_object_possessive() -> String {
    match crate::compiled_text::normalize_common::triggering_stack_object_noun() {
        Some(noun) => format!("that {noun}'s"),
        None => "that object's".to_string(),
    }
}

/// The verb of a single-clause condition, as its renderer chose it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ConditionVerb {
    /// "is" ("it's" after the pronoun).
    Is,
    /// "was".
    Was,
    /// "has" followed by what the subject possesses ("it has flying").
    Has,
    /// "has" as the auxiliary of a perfect ("this creature has dealt damage").
    HasDone,
    /// "hasn't", the denied perfect ("this permanent hasn't dealt damage
    /// yet").
    HasNotDone,
    /// "have", of the player addressed as "you" ("you have no cards in
    /// hand").
    Have,
    /// "controls" ("that player controls a commander").
    Controls,
    /// A completed action, by its past tense and base form ("discarded" /
    /// "didn't discard").
    Did { past: &'static str, base: &'static str },
}

/// Who or what a single-clause condition is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ConditionSubject {
    /// The pronoun "it".
    It,
    /// The trigger's event object, named "that object".
    ThatObject,
    /// The ability's own source ("this creature", "this permanent").
    Source(String),
    /// Any other noun phrase ("that creature", "a land card").
    Named(String),
    /// The ability's controller, addressed as "you".
    You,
    /// The player an enclosing instruction or event already names, "that
    /// player".
    ThatPlayer,
}

impl ConditionSubject {
    pub(crate) fn text(&self) -> &str {
        match self {
            Self::It => "it",
            Self::You => "you",
            Self::ThatObject => "that object",
            Self::ThatPlayer => "that player",
            Self::Source(text) | Self::Named(text) => text,
        }
    }
}

/// A condition that is one subject-verb-predicate clause, in the parts its
/// renderer assembled it from. A composer that needs the clause negated, in
/// another tense or under a shared subject asks for these parts (see
/// [`describe_condition_clause`]) instead of taking the finished text apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ConditionClause {
    pub(crate) subject: ConditionSubject,
    pub(crate) verb: ConditionVerb,
    /// Everything after the verb.
    pub(crate) predicate: String,
    /// A qualifier that closes the predicate and that coordinated predicates
    /// share ("attacking or blocking alone").
    pub(crate) shared_tail: Option<&'static str>,
}

impl ConditionClause {
    pub(crate) fn new(subject: ConditionSubject, verb: ConditionVerb, predicate: &str) -> Self {
        Self { subject, verb, predicate: predicate.to_string(), shared_tail: None }
    }

    fn predicate_with_tail(&self) -> String {
        match self.shared_tail {
            Some(tail) => format!("{} {tail}", self.predicate),
            None => self.predicate.clone(),
        }
    }

    /// The clause as its renderer prints it.
    pub(crate) fn text(&self) -> String {
        let predicate = self.predicate_with_tail();
        match (&self.subject, self.verb) {
            (ConditionSubject::It, ConditionVerb::Is) => format!("it's {predicate}"),
            (subject, verb) => {
                let verb = match verb {
                    ConditionVerb::Is => "is",
                    ConditionVerb::Was => "was",
                    ConditionVerb::Has | ConditionVerb::HasDone => "has",
                    ConditionVerb::HasNotDone => "hasn't",
                    ConditionVerb::Have => "have",
                    ConditionVerb::Controls => "controls",
                    ConditionVerb::Did { past, .. } => past,
                };
                format!("{} {verb} {predicate}", subject.text())
            }
        }
    }

    /// The clause denied by its own verb ("it isn't a creature", "that card
    /// wasn't put onto the battlefield this way", "it doesn't have rampage").
    pub(crate) fn negated_text(&self) -> String {
        let verb = match self.verb {
            ConditionVerb::Is => "isn't",
            ConditionVerb::Was => "wasn't",
            ConditionVerb::Has => "doesn't have",
            ConditionVerb::HasDone => "hasn't",
            ConditionVerb::HasNotDone => "has",
            ConditionVerb::Have => "don't have",
            ConditionVerb::Controls => "doesn't control",
            ConditionVerb::Did { base, .. } => return format!(
                "{} didn't {base} {}",
                self.subject.text(),
                self.predicate_with_tail()
            ),
        };
        format!("{} {verb} {}", self.subject.text(), self.predicate_with_tail())
    }

    /// The clause with its subject read as the plural pronoun "they" ("they
    /// control a commander", "they have no cards in hand"), when its verb
    /// has a plural form here.
    pub(crate) fn text_about_them(&self) -> Option<String> {
        let verb = match self.verb {
            ConditionVerb::Controls => "control",
            ConditionVerb::Has => "have",
            _ => return None,
        };
        Some(format!("they {verb} {}", self.predicate_with_tail()))
    }

    /// The clause as a relative clause on its subject ("who has three or
    /// more poison counters", "who didn't discard a card this way" when
    /// `negated`).
    pub(crate) fn relative_text(&self, negated: bool) -> Option<String> {
        let predicate = self.predicate_with_tail();
        match (self.verb, negated) {
            (ConditionVerb::Has, false) => Some(format!("who has {predicate}")),
            (ConditionVerb::Controls, false) => Some(format!("who controls {predicate}")),
            (ConditionVerb::Did { past, .. }, false) => Some(format!("who {past} {predicate}")),
            (ConditionVerb::Did { base, .. }, true) => Some(format!("who didn't {base} {predicate}")),
            _ => None,
        }
    }
}

thread_local! {
    /// How many `describe_condition` calls are on the stack.
    static CONDITION_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Open requests for a condition's clause parts: the depth of the
    /// `describe_condition` call each one is about, and the parts that call's
    /// renderer reported.
    static CONDITION_CLAUSE_REQUESTS: std::cell::RefCell<Vec<(usize, Option<ConditionClause>)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Render a single-clause condition from its parts and report the parts to
/// the composer that asked for this condition's clause, if one did.
pub(crate) fn condition_clause(
    subject: ConditionSubject,
    verb: ConditionVerb,
    predicate: &str,
) -> String {
    report_condition_clause(ConditionClause::new(subject, verb, predicate))
}

/// A clause about `player`, whose finished wording is `text`: the parts are
/// reported when the player is the one an enclosing instruction names and
/// `text` is exactly "that player <verb> <predicate>".
fn that_player_condition_clause(
    player: &PlayerFilter,
    verb: ConditionVerb,
    predicate: &str,
    text: String,
) -> String {
    if *player == PlayerFilter::IteratedPlayer {
        let clause = ConditionClause::new(ConditionSubject::ThatPlayer, verb, predicate);
        if clause.text() == text {
            return report_condition_clause(clause);
        }
    }
    text
}

/// [`condition_clause`] for parts that are already assembled.
pub(crate) fn report_condition_clause(clause: ConditionClause) -> String {
    let text = clause.text();
    let depth = CONDITION_DEPTH.with(|depth| depth.get());
    CONDITION_CLAUSE_REQUESTS.with(|requests| {
        if let Some((requested_depth, slot)) = requests.borrow_mut().last_mut()
            && *requested_depth == depth
        {
            *slot = Some(clause);
        }
    });
    text
}

/// A condition's text together with its clause parts, when its renderer
/// built it as one subject-verb-predicate clause.
pub(crate) fn describe_condition_clause(condition: &Condition) -> (String, Option<ConditionClause>) {
    struct Request;
    impl Drop for Request {
        fn drop(&mut self) {
            CONDITION_CLAUSE_REQUESTS.with(|requests| {
                requests.borrow_mut().pop();
            });
        }
    }
    let depth = CONDITION_DEPTH.with(|depth| depth.get()) + 1;
    CONDITION_CLAUSE_REQUESTS.with(|requests| requests.borrow_mut().push((depth, None)));
    let request = Request;
    let text = describe_condition(condition);
    let clause = CONDITION_CLAUSE_REQUESTS
        .with(|requests| requests.borrow_mut().last_mut().and_then(|(_, slot)| slot.take()));
    drop(request);
    // Parts reported for a clause that the renderer went on to extend or
    // replace are not this condition's parts.
    let clause = clause.filter(|clause| clause.text() == text);
    (text, clause)
}

/// The window an activation timing names ("during your draw step", "as an
/// instant"), as a timing-restriction condition states it.
pub(crate) fn describe_activation_timing_window(
    timing: &crate::ability::ActivationTiming,
) -> &'static str {
    match timing {
        crate::ability::ActivationTiming::AnyTime => "any time",
        crate::ability::ActivationTiming::AsInstant => "as an instant",
        crate::ability::ActivationTiming::SorcerySpeed => "sorcery speed",
        crate::ability::ActivationTiming::DuringCombat => "during combat",
        crate::ability::ActivationTiming::OncePerTurn => "once per turn",
        crate::ability::ActivationTiming::DuringOpponentsTurn => "during opponents' turns",
        crate::ability::ActivationTiming::AnyTimeByEnchantedCreatureController => "by the controller of the enchanted creature",
        crate::ability::ActivationTiming::AnyTimeByOpponents => "by an opponent",
        crate::ability::ActivationTiming::AnyTimeBySourceOwner => "by its owner",
        crate::ability::ActivationTiming::SorcerySpeedByOpponents => {
            "by an opponent at sorcery speed"
        }
        crate::ability::ActivationTiming::DeclareAttackersStepByAttackedPlayer => {
            "by the attacked player during the declare attackers step"
        }
        crate::ability::ActivationTiming::AnyPlayerDuringTheirTurnBeforeEndStep => {
            "during the activating player's turn before the end step"
        }
        crate::ability::ActivationTiming::AnyPlayerDuringTheirTurn => {
            "during the activating player's turn"
        }
        crate::ability::ActivationTiming::DuringSourceOwnersUpkeep => {
            "during this card's owner's upkeep"
        }
        crate::ability::ActivationTiming::DuringYourUpkeep => "during your upkeep",
        crate::ability::ActivationTiming::DuringOpponentsUpkeep => {
            "during an opponent's upkeep"
        }
        crate::ability::ActivationTiming::DuringAnyUpkeep => "during any upkeep step",
        crate::ability::ActivationTiming::AnyTimeByGrantingPlayer(_) => {
            "by the player who granted it"
        }
        timing => timing.step_window_phrase().unwrap_or("any time"),
    }
}

pub(crate) fn describe_condition(condition: &Condition) -> String {
    struct Depth;
    impl Drop for Depth {
        fn drop(&mut self) {
            CONDITION_DEPTH.with(|depth| depth.set(depth.get() - 1));
        }
    }
    CONDITION_DEPTH.with(|depth| depth.set(depth.get() + 1));
    let _depth = Depth;
    describe_condition_body(condition)
}

fn describe_condition_body(condition: &Condition) -> String {
    use crate::effect::ValueComparisonOperator;

    if matches!(condition, Condition::ValueComparison {
        left: Value::LifeTotal(PlayerFilter::You),
        operator: ValueComparisonOperator::Equal,
        right: Value::MaximumLifeTotal(PlayerFilter::Any),
    }) {
        return "you have the most life or are tied for most life".to_string();
    }
    if let Condition::Or(empty, greater) = condition
        && matches!(empty.as_ref(), Condition::ValueComparison {
            left: Value::CountPlayers(PlayerFilter::Opponent),
            operator: ValueComparisonOperator::Equal,
            right: Value::Fixed(0),
        })
        && matches!(greater.as_ref(), Condition::ValueComparison {
            left: Value::LifeTotal(PlayerFilter::You),
            operator: ValueComparisonOperator::GreaterThan,
            right: Value::MaximumLifeTotal(PlayerFilter::Opponent),
        })
    {
        return "you have more life than each opponent".to_string();
    }
    if let Some(text) = describe_controls_permanent_of_each_color(condition) {
        return text;
    }
    // "if you had 200 or more cards in your starting deck" (Whtz, the
    // Bibliophile): the starting deck is fixed when the game begins.
    if let Condition::ValueComparison {
        left,
        operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
        right,
    } = condition
        && matches!(left.unhinted(), Value::StartingDeckSize(PlayerFilter::You))
        && let Value::Fixed(count) = right.unhinted()
    {
        return format!("you had {count} or more cards in your starting deck");
    }
    // "if Edgar Markov is in the command zone or on the battlefield"
    // (eminence, CR 207.2c): the card's own location in either zone names
    // the card once.
    if let Condition::Or(left, right) = condition
        && let (Condition::SourceIsInZone(first), Condition::SourceIsInZone(second)) =
            (left.as_ref(), right.as_ref())
        && let Some(name) = crate::compiled_text::normalize_common::audit_card_name()
    {
        let location = |zone: &Zone| match zone {
            Zone::Command => Some("in the command zone"),
            Zone::Graveyard => Some("in your graveyard"),
            Zone::Hand => Some("in your hand"),
            Zone::Exile => Some("in exile"),
            Zone::Battlefield => Some("on the battlefield"),
            _ => None,
        };
        if let (Some(first), Some(second)) = (location(first), location(second)) {
            return format!("{name} is {first} or {second}");
        }
    }
    // "if it has greater power or toughness than Hulkling" (Hulkling,
    // Burgeoning Bruiser): the triggering object beats this source in
    // either characteristic.
    if let Condition::Or(left, right) = condition {
        let beats_source = |condition: &Condition, power: bool| {
            let Condition::TaggedObjectMatches(tag, filter) = condition else {
                return false;
            };
            let (compared, other, source) = if power {
                (&filter.power, &filter.toughness, Value::SourcePower)
            } else {
                (&filter.toughness, &filter.power, Value::SourceToughness)
            };
            let mut bare = filter.clone();
            bare.power = None;
            bare.toughness = None;
            bare.zone = None;
            tag.as_str() == "triggering"
                && other.is_none()
                && bare == ObjectFilter::default()
                && matches!(
                    compared,
                    Some(crate::filter::Comparison::GreaterThanExpr(value))
                        if value.unhinted() == &source
                )
        };
        if beats_source(left, true) && beats_source(right, false) {
            return "it has greater power or toughness than this creature".to_string();
        }
    }
    // "If you put two or more +1/+1 counters on creatures this way" (Guinan,
    // Ancient Advisor): a threshold on the counters the ability just put.
    if let Condition::ValueComparison {
        left,
        operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
        right,
    } = condition
        && let Value::PriorEffectMetric { query, .. } = left.unhinted()
        && query.metric == crate::effect::EffectMetric::CountersPut
        && query.player.is_none()
        && let Value::Fixed(count @ 2..) = right.unhinted()
    {
        let kind = query
            .counter_type
            .map(|kind| format!("{} ", describe_counter_type(kind)))
            .unwrap_or_default();
        let recipients = query
            .filter
            .as_ref()
            .map(|_| format!(" on {}", prior_effect_query_noun(query, true)))
            .unwrap_or_default();
        let count = number_word(*count).unwrap_or_else(|| count.to_string());
        return format!("you put {count} or more {kind}counters{recipients} this way");
    }
    // A last-known check that the object was a permanent, made on an object
    // that just left the battlefield, is necessarily true: only the other
    // half reads, through the shared conjunction reading below ("If it
    // was dealt damage this turn", Sold Out; "if 4 or more damage was dealt
    // to it this turn", Burning-Eye Zubera).
    let guarded_by_last_known_permanent = matches!(condition, Condition::And(left, right)
        if is_last_known_bare_permanent_condition(left)
            || is_last_known_bare_permanent_condition(right));
    // The attachment check only anchors a damage history to the equipped
    // host ("if equipped creature didn't deal combat damage to a creature
    // this turn", Thirsting Axe): one predicate, read below.
    let attached_damage_history_anchor = matches!(condition, Condition::And(left, right)
        if matches!(left.as_ref(), Condition::AttachedToSourceMatches(_))
            && matches!(right.as_ref(), Condition::ValueComparison {
                left: Value::DamageHistory(query),
                operator: crate::effect::ValueComparisonOperator::Equal,
                right: Value::Fixed(0),
            } if matches!(query.sources, ironsmith_core::DamageHistorySources::SourceAttachedObject)));
    if let Condition::CountComparison {
        count: crate::static_abilities::AnthemCountExpression::MatchingFilter(filter),
        comparison: crate::effect::Comparison::GreaterThanOrEqual(1),
        ..
    } = condition
        && filter.zone == Some(Zone::Battlefield)
        && matches!(&filter.in_combat_with, Some(crate::filter::ObjectRef::Tagged(tag)) if matches!(tag.as_str(), "equipped" | "enchanted"))
        && !filter.blocking
        && !filter.attacking
    {
        let mut partner = filter.clone();
        partner.zone = None;
        partner.in_combat_with = None;
        let described = partner.description();
        return format!("it's blocking or blocked by {}", ensure_indefinite_article(&described));
    }
    if ironsmith_core::semantic_audit::semantic_audit_active()
        && !guarded_by_last_known_permanent
        && !attached_damage_history_anchor
    {
        // "you've done all four this turn" (Avatar Aang): only the authored
        // anaphor, retained as a typed hint on every restated threshold.
        if let Some(text) = describe_all_listed_actions_done_condition(condition) {
            return text;
        }
        // Prose coalescing such as "you've done all three" loses the identity
        // of the individual predicates. Preserve the logical tree in audits.
        // Bracketed groups would be stripped later as annotations, erasing
        // the operands, so a nested group of the other connective reads as
        // "both ... and ..." / "either ... or ...".
        fn operand(condition: &Condition, outer_is_and: bool) -> String {
            match condition {
                Condition::Or(a, b) if outer_is_and => {
                    format!("either {} or {}", operand(a, false), operand(b, false))
                }
                Condition::And(a, b) if !outer_is_and => {
                    format!("both {} and {}", operand(a, true), operand(b, true))
                }
                Condition::And(a, b) => format!("{} and {}", operand(a, true), operand(b, true)),
                Condition::Or(a, b) => format!("{} or {}", operand(a, false), operand(b, false)),
                other => describe_condition(other),
            }
        }
        // "if this card is suspended" (CR 702.62b): the source in exile with
        // a time counter on it is one structural predicate; the logical-tree
        // reading below would split it into "this card is exiled and this
        // permanent has a time counter on it".
        if let Condition::And(left, right) = condition
            && let Some(text) = describe_source_exiled_with_counter_condition(left, right)
        {
            return text;
        }
        // "if this creature didn't attack or come under your control this
        // turn" (Mad Dog): two negated source-activity predicates sharing
        // one subject and window.
        if let Condition::And(left, right) = condition
            && let Some(text) = describe_source_neither_attacked_nor_entered_condition(left, right)
        {
            return text;
        }
        // "it's attacking alone": the source attacks and it is the only
        // attacking creature (a structural pair, not prose).
        if let Condition::And(left, right) = condition
            && matches!(left.as_ref(), Condition::SourceIsAttacking)
            && let Condition::CountComparison {
                count: crate::static_abilities::AnthemCountExpression::MatchingFilter(counted),
                comparison: crate::effect::Comparison::Equal(1),
                ..
            } = right.as_ref()
            && counted.attacking
            && counted.card_types.as_slice() == [CardType::Creature]
            && counted.controller.is_none()
            && !counted.source
            && counted.tagged_constraints.is_empty()
            && counted.subtypes.is_empty()
        {
            return "it's attacking alone".to_string();
        }
        // "if you cast it from anywhere other than your hand" (Alex Wilder,
        // Runaway): the triggering object was cast, and not from a hand.
        if let Condition::And(left, right) = condition
            && matches!(
                left.as_ref(),
                Condition::TurnHistory(ironsmith_core::TurnHistoryCondition::TriggeringObjectWasCast)
            )
            && let Condition::Not(inner) = right.as_ref()
            && matches!(
                inner.as_ref(),
                Condition::TurnHistory(
                    ironsmith_core::TurnHistoryCondition::TriggeringObjectWasCastFromZone(Zone::Hand)
                )
            )
        {
            return "you cast it from anywhere other than your hand".to_string();
        }
        // "if this creature was cast this turn" (Rock Jockey): the source was
        // cast and entered the battlefield this turn, one structural predicate.
        if let Condition::And(left, right) = condition
            && let Condition::TurnHistory(ironsmith_core::TurnHistoryCondition::SourceWasCast {
                surface,
            }) = left.as_ref()
            && matches!(
                right.as_ref(),
                Condition::TurnHistory(
                    ironsmith_core::TurnHistoryCondition::SourceEnteredBattlefieldThisTurn { .. }
                )
            )
        {
            let subject = match surface {
                crate::target::SourceReferenceSurface::ThisPermanentType(noun) => {
                    format!("this {noun}")
                }
                other => other.display_text(),
            };
            return format!("{subject} was cast this turn");
        }
        // "it exploited that creature" (CR 702.110): the exploited tag names
        // the triggering object and the exploiter tag names the source; the
        // pair is one structural predicate that reads both operands.
        if let Condition::And(left, right) = condition
            && let Some(text) = describe_source_exploited_triggering_condition(left, right)
        {
            return text;
        }
        // "you gained or lost life this turn" / "you gained and lost life
        // this turn": a gained-life presence check paired with a lost-life
        // one, both about you.
        let you_life_change = |condition: &Condition, gained: bool| match condition {
            Condition::ValueComparison { left, operator, right } => {
                *operator == crate::effect::ValueComparisonOperator::GreaterThanOrEqual
                    && right.unhinted() == &Value::Fixed(1)
                    && if gained {
                        matches!(left.unhinted(), Value::LifeGainedThisTurn(PlayerFilter::You))
                    } else {
                        matches!(left.unhinted(), Value::LifeLostThisTurn(PlayerFilter::You))
                    }
            }
            Condition::PlayerGainedLifeThisTurnOrMore { player, count } => {
                gained && *player == PlayerFilter::You && *count <= 1
            }
            _ => false,
        };
        if let Condition::And(left, right) | Condition::Or(left, right) = condition
            && ((you_life_change(left.as_ref(), true) && you_life_change(right.as_ref(), false))
                || (you_life_change(right.as_ref(), true) && you_life_change(left.as_ref(), false)))
        {
            let connective = if matches!(condition, Condition::And(..)) { "and" } else { "or" };
            return format!("you gained {connective} lost life this turn");
        }
        // "you control creatures named Mine Worker and Tower Worker": each
        // conjunct is the same controls check differing only in the name.
        if let Some(named_list) = describe_named_list_control_condition(condition) {
            return named_list;
        }
        // "it's the first instant spell, the first sorcery spell, or the
        // first Otter spell you've cast this turn": every disjunct is the
        // same player's triggering-spell ordinal query.
        if let Condition::Or(left, right) = condition {
            let mut ordinal_fragments = Vec::new();
            if let Some(left_player) =
                collect_triggering_spell_ordinal_fragments(left, &mut ordinal_fragments)
                && let Some(right_player) =
                    collect_triggering_spell_ordinal_fragments(right, &mut ordinal_fragments)
                && left_player == right_player
                && ordinal_fragments.len() > 1
            {
                return describe_triggering_spell_ordinal_sentence(
                    &left_player,
                    &ordinal_fragments,
                );
            }
        }
        // Exact structural Or readers (they read every operand) take
        // precedence over the generic logical-tree reading.
        if let Condition::Or(left, right) = condition {
            // "you revealed a Dragon card or controlled a Dragon as you cast
            // this spell" (Silumgar's Scorn, Scaleguard Sentinels).
            if let Some(text) = describe_behold_or_controlled_subtype_condition(left, right) {
                return text;
            }
            // "you've played a land or cast a spell this turn from anywhere
            // other than your hand" (Spider-Man 2099): one played-from-zone
            // history per zone other than the hand, every such zone present.
            if let Some(text) = describe_played_from_anywhere_but_hand_audit(condition) {
                return text;
            }
        }
        // "if it isn't a creature or Vehicle" (Lifecraft Awakening): a
        // negated disjunction of tests on one tagged object is one negated
        // predicate on that object.
        if let Condition::Not(inner) = condition
            && let Condition::Or(left, right) = inner.as_ref()
            && let (
                Condition::TaggedObjectMatches(left_tag, left_filter),
                Condition::TaggedObjectMatches(right_tag, right_filter),
            ) = (left.as_ref(), right.as_ref())
            && left_tag == right_tag
            && left_filter.tagged_constraints.is_empty()
            && right_filter.tagged_constraints.is_empty()
        {
            return format!(
                "it isn't {} or {}",
                ensure_indefinite_article(&left_filter.description()),
                ensure_indefinite_article(&right_filter.description())
            );
        }
        // "if it has greater power or toughness than this creature"
        // (Hulkling, Propagator Drone): the triggering object's power
        // exceeds the source's or its toughness does.
        if let Condition::Or(left, right) = condition
            && let (
                Condition::TaggedObjectMatches(left_tag, left_filter),
                Condition::TaggedObjectMatches(right_tag, right_filter),
            ) = (left.as_ref(), right.as_ref())
            && left_tag == right_tag
            && left_tag.as_str() == "triggering"
            && {
                let exceeds_source = |filter: &ObjectFilter, power: bool| {
                    let mut rest = filter.clone();
                    let slot = if power { rest.power.take() } else { rest.toughness.take() };
                    rest.union_surface = Default::default();
                    let expected = if power { Value::SourcePower } else { Value::SourceToughness };
                    matches!(slot, Some(crate::filter::Comparison::GreaterThanExpr(value))
                        if *value.unhinted() == expected)
                        && rest == ObjectFilter::default()
                };
                exceeds_source(left_filter, true) && exceeds_source(right_filter, false)
            }
        {
            return "it has greater power or toughness than this creature".to_string();
        }
        match condition {
            Condition::And(..) => return operand(condition, true),
            Condition::Or(..) => return operand(condition, false),
            Condition::Not(inner) if matches!(inner.as_ref(), Condition::And(..) | Condition::Or(..)) => {
                return format!("it is not the case that {}", describe_condition(inner));
            }
            _ => {}
        }
    }
    let (result_condition, negated) = match condition {
        Condition::Not(inner) => (inner.as_ref(), true),
        condition => (condition, false),
    };
    if let Condition::ValueComparison { left, operator, right } = result_condition
        && *operator == crate::effect::ValueComparisonOperator::GreaterThanOrEqual
        && right.unhinted() == &Value::Fixed(1)
        && let Value::PriorEffectMetric { query, .. } = left.unhinted()
        && query.action == Some(crate::effect::PriorEffectAction::Drawn)
        && query.source == crate::effect::EffectMetricSource::AffectedObjects
        && query.metric == crate::effect::EffectMetric::Count
        && query.player == Some(PlayerFilter::You)
        && query.filter.as_ref().is_none_or(|filter| *filter == ObjectFilter::default())
        && query.counter_type.is_none()
    {
        return if negated { "you don't draw a card this way" } else { "you draw a card this way" }.into();
    }
    // "if life was paid to activate it" (Verrak, Warped Sengir): any life
    // paid as part of the triggering activation's cost.
    if let Condition::ValueComparison { left, operator, right } = result_condition
        && *operator == crate::effect::ValueComparisonOperator::GreaterThanOrEqual
        && right.unhinted() == &Value::Fixed(1)
        && matches!(
            left.unhinted(),
            Value::EventValue(EventValueSpec::LifePaidToActivate)
        )
    {
        return if negated {
            "no life was paid to activate it"
        } else {
            "life was paid to activate it"
        }
        .into();
    }
    // "if two or more of those creatures are attacking you and/or
    // planeswalkers you control" (Mangara, Tomik): the triggering attacking
    // player's creatures, counted by their attack target.
    if !negated
        && let Condition::ValueComparison { left, operator, right } = result_condition
        && *operator == crate::effect::ValueComparisonOperator::GreaterThanOrEqual
        && let Value::Count(filter) = left.unhinted()
        && let Value::Fixed(count) = right.unhinted()
        && *count >= 1
        && filter.attacking
        && matches!(
            &filter.controller,
            Some(
                PlayerFilter::ControllerOf(crate::filter::ObjectRef::Tagged(tag))
                    | PlayerFilter::AliasedControllerOf(crate::filter::ObjectRef::Tagged(tag))
            ) if tag.as_str() == "triggering"
        )
        && let Some(PlayerFilter::You) = &filter.attacking_player_or_planeswalker_controlled_by
    {
        let count_text =
            small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
        let target = if filter.attacking_player_only || filter.targets_only_player.is_some() {
            "you"
        } else {
            "you and/or planeswalkers you control"
        };
        return format!("{count_text} or more of those creatures are attacking {target}");
    }
    // "if all lands on the battlefield are Islands" (Quicksilver Fountain):
    // the count of a set equals the count of its members that have one more
    // subtype.
    if !negated
        && let Condition::ValueComparison { left, operator, right } = result_condition
        && *operator == crate::effect::ValueComparisonOperator::Equal
        && let Value::Count(all) = left.unhinted()
        && let Value::Count(subset) = right.unhinted()
        && let Some(subtype) = match (subset.subtypes.as_slice(), subset.all_subtypes.as_slice()) {
            ([subtype], []) | ([], [subtype]) => Some(subtype),
            _ => None,
        }
        && !all.subtypes.contains(subtype)
        && !all.all_subtypes.contains(subtype)
        && {
            let mut stripped = subset.clone();
            stripped.subtypes.clear();
            stripped.all_subtypes.clear();
            stripped.union_surface = all.union_surface.clone();
            stripped == *all
        }
    {
        let noun = pluralize_noun_phrase(all.describe().without_article());
        let location = if all.zone == Some(Zone::Battlefield)
            && all.controller.is_none()
        {
            " on the battlefield"
        } else {
            ""
        };
        let subtype_noun = pluralize_noun_phrase(&subtype.to_string());
        return format!("all {noun}{location} are {subtype_noun}");
    }
    // "If that opponent's speed is greater than each other player's speed"
    // (Spikeshell Harrier): a strict maximum over every other player.
    if !negated
        && let Condition::ValueComparison { left, operator, right } = result_condition
        && *operator == crate::effect::ValueComparisonOperator::GreaterThan
        && let Value::Speed(player) = left.unhinted()
        && let Value::MaxSpeed(PlayerFilter::Excluding { base, excluded }) = right.unhinted()
        && matches!(base.as_ref(), PlayerFilter::Any)
        && excluded.as_ref() == player
    {
        return format!(
            "{} speed is greater than each other player's speed",
            describe_possessive_player_filter(player)
        );
    }
    // "If the player mills at least one creature card this way" (Anowon):
    // a typed existence check over the cards a prior mill moved.
    if !negated
        && let Condition::ValueComparison { left, operator, right } = result_condition
        && *operator == crate::effect::ValueComparisonOperator::GreaterThanOrEqual
        && right.unhinted() == &Value::Fixed(1)
        && let Value::PriorEffectMetric { query, .. } = left.unhinted()
        && query.action == Some(crate::effect::PriorEffectAction::Milled)
        && query.source == crate::effect::EffectMetricSource::AffectedObjects
        && query.metric == crate::effect::EffectMetric::Count
        && query.counter_type.is_none()
        && query.original_destination.is_none()
        && let Some(filter) = query.filter.as_ref()
        && filter.tagged_constraints.is_empty()
        && !filter.card_types.is_empty()
    {
        let description = filter.description();
        let noun = strip_indefinite_article(&description).trim().to_string();
        let card = format!("{noun} card");
        return format!("{} was milled this way", with_indefinite_article(&card));
    }
    // "If you do, an opponent guesses ... If they guessed wrong, ..." (The
    // Toymaker's Trap): the secret-number procedure gates on the tagged
    // chooser/guesser groups being nonempty.
    if !negated
        && let Condition::ValueComparison { left, operator, right } = result_condition
        && *operator == crate::effect::ValueComparisonOperator::GreaterThan
        && right.unhinted() == &Value::Fixed(0)
        && let Value::CountPlayers(PlayerFilter::TaggedPlayer(tag)) = left.unhinted()
    {
        if *tag == ironsmith_core::player_guess_tag(false) {
            return "they guessed wrong".to_string();
        }
        if *tag == ironsmith_core::player_guess_tag(true) {
            return "they guessed right".to_string();
        }
        if *tag == ironsmith_core::player_number_extreme_tag(true) {
            return "you do".to_string();
        }
    }
    // "If two or more cards are exiled this way" (Mysterious Stranger): a
    // plain card-count threshold over a prior exile's results.
    if !negated
        && let Condition::ValueComparison { left, operator, right } = result_condition
        && *operator == crate::effect::ValueComparisonOperator::GreaterThanOrEqual
        && let Value::Fixed(threshold) = right.unhinted()
        && *threshold >= 2
        && let Value::PriorEffectMetric { query, .. } = left.unhinted()
        && query.action == Some(crate::effect::PriorEffectAction::Exiled)
        && query.source == crate::effect::EffectMetricSource::AffectedObjects
        && query.metric == crate::effect::EffectMetric::Count
        && query.counter_type.is_none()
        && query.player.is_none()
        && query.filter.as_ref().is_none_or(|filter| {
            let mut bare = filter.clone();
            bare.union_surface = Default::default();
            bare == ObjectFilter::default()
        })
        && let Some(count_word) = small_number_word(*threshold as u32)
    {
        return format!("{count_word} or more cards are exiled this way");
    }
    // "If that library contains exactly the chosen number of cards with the
    // chosen name" (Mindblaze): the chosen-name count over an already-targeted
    // player's library equals the chosen number.
    if !negated
        && let Condition::ValueComparison { left, operator, right } = result_condition
        && *operator == crate::effect::ValueComparisonOperator::Equal
        && let Value::Count(filter) = left.unhinted()
        && filter.zone == Some(Zone::Library)
        && matches!(filter.owner, Some(PlayerFilter::Target(_)))
        && filter.name.as_deref() == Some("{chosen name}")
        && {
            let mut bare = filter.clone();
            bare.zone = None;
            bare.owner = None;
            bare.name = None;
            bare.union_surface = Default::default();
            bare == ObjectFilter::default()
        }
        && let Value::PriorEffectMetric { query: chosen, .. } = right.unhinted()
        && chosen.action == Some(crate::effect::PriorEffectAction::ChosenNumber)
    {
        return "that library contains exactly the chosen number of cards with the chosen name"
            .to_string();
    }
    // "If that opponent reveals exactly the chosen number of cards of the
    // chosen color" (Scrying Glass): the revealed chosen-color count equals
    // the chosen number.
    if !negated
        && let Condition::ValueComparison { left, operator, right } = result_condition
        && *operator == crate::effect::ValueComparisonOperator::Equal
        && let Value::PriorEffectMetric { query: revealed, .. } = left.unhinted()
        && revealed.action == Some(crate::effect::PriorEffectAction::Revealed)
        && revealed.source == crate::effect::EffectMetricSource::AffectedObjects
        && revealed.metric == crate::effect::EffectMetric::Count
        && revealed.counter_type.is_none()
        && revealed.filter.as_ref().is_some_and(|filter| {
            let mut bare = filter.clone();
            bare.union_surface = Default::default();
            bare.chosen_color = false;
            filter.chosen_color && bare == ObjectFilter::default()
        })
        && let Value::PriorEffectMetric { query: chosen, .. } = right.unhinted()
        && chosen.action == Some(crate::effect::PriorEffectAction::ChosenNumber)
    {
        return "that player reveals exactly the chosen number of cards of the chosen color"
            .to_string();
    }
    // "if a Giant, Wizard, or spell you controlled dealt damage to it this
    // turn" (Aegar): any damage this turn from one of your typed sources to
    // the referenced recipient.
    if !negated
        && let Condition::ValueComparison { left, operator, right } = result_condition
        && *operator == crate::effect::ValueComparisonOperator::GreaterThan
        && right.unhinted() == &Value::Fixed(0)
        && let Value::DamageHistory(query) = left.unhinted()
        && query.reduction == ironsmith_core::DamageHistoryReduction::Total
        && query.combat.is_none()
        && matches!(
            &query.recipients,
            ironsmith_core::DamageHistoryRecipients::Reference(spec)
                if matches!(spec.unhinted(), ChooseSpec::Tagged(_))
        )
        && let ironsmith_core::DamageHistorySources::Matching(filter) = &query.sources
        && filter.controller == Some(PlayerFilter::You)
        && filter.any_of.len() >= 2
    {
        let nouns = filter
            .any_of
            .iter()
            .map(|branch| {
                if let [subtype] = branch.subtypes.as_slice()
                    && branch.card_types.is_empty()
                    && branch.stack_kind.is_none()
                {
                    Some(subtype.to_string())
                } else if branch.stack_kind == Some(ironsmith_core::StackObjectKind::Spell)
                    && branch.subtypes.is_empty()
                    && branch.card_types.is_empty()
                {
                    Some("spell".to_string())
                } else {
                    None
                }
            })
            .collect::<Option<Vec<_>>>();
        if let Some(nouns) = nouns {
            let list = join_with_or(&nouns);
            return format!(
                "{} you controlled dealt damage to it this turn",
                with_indefinite_article(&list)
            );
        }
    }
    // "If you rolled 6 exactly seven times" (Luck Bobblehead): an exact count
    // of one face among your retained roll results.
    if !negated
        && let Condition::ValueComparison { left, operator, right } = result_condition
        && *operator == crate::effect::ValueComparisonOperator::Equal
        && let Value::Fixed(times) = right.unhinted()
        && *times > 0
        && let Value::PriorEffectMetric { query, .. } = left.unhinted()
        && let crate::effect::EffectMetric::DieResultsEqual(face) = &query.metric
        && query.action == Some(crate::effect::PriorEffectAction::Rolled)
        && query.source == crate::effect::EffectMetricSource::Outcome
        && query.player.is_none()
        && query.filter.is_none()
    {
        let times = match *times {
            1 => "once".to_string(),
            2 => "twice".to_string(),
            n => format!(
                "{} times",
                small_number_word(n as u32).unwrap_or_else(|| n.to_string())
            ),
        };
        return format!("you rolled {face} exactly {times}");
    }
    // "if any of those creatures have power or toughness equal to the chosen
    // number" (Squall, Gunblade Duelist): a census of the attacking group.
    if !negated
        && let Condition::ValueComparison { left, operator, right } = result_condition
        && *operator == crate::effect::ValueComparisonOperator::GreaterThan
        && right.unhinted() == &Value::Fixed(0)
        && let Value::Count(group) = left.unhinted()
        && let [power_arm, toughness_arm] = group.any_of.as_slice()
        && {
            let mut rest = group.clone();
            rest.any_of.clear();
            rest.union_surface = Default::default();
            rest == ObjectFilter::default()
        }
        && power_arm.power.is_some()
        && power_arm.toughness.is_none()
        && toughness_arm.toughness.is_some()
        && toughness_arm.power.is_none()
        && power_arm.power == toughness_arm.toughness
        && [power_arm, toughness_arm].iter().all(|arm| {
            matches!(
                arm.tagged_constraints.as_slice(),
                [constraint] if constraint.tag.as_str() == "__attacking_group__"
                    && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            ) && {
                let mut rest = (*arm).clone();
                rest.tagged_constraints.clear();
                rest.power = None;
                rest.toughness = None;
                rest.union_surface = Default::default();
                rest == ObjectFilter::default()
            }
        })
    {
        let mut power_only = power_arm.clone();
        power_only.tagged_constraints.clear();
        let described = power_only.description();
        if let Some((_, comparison)) = described.split_once("power ") {
            return format!("any of those creatures have power or toughness {comparison}");
        }
    }
    // "you may cast that card without paying its mana cost if the two spells
    // have the same mana value" (Powerbalance): the triggering spell against
    // the card just revealed to be cast.
    if !negated
        && let Condition::ValueComparison { left, operator, right } = result_condition
        && *operator == crate::effect::ValueComparisonOperator::Equal
        && let Value::ManaValueOf(left_spec) = left.unhinted()
        && let Value::ManaValueOf(right_spec) = right.unhinted()
        && matches!(left_spec.as_ref(), ChooseSpec::Tagged(tag) if tag.as_str() == "triggering")
        && matches!(
            right_spec.as_ref(),
            ChooseSpec::Tagged(tag) if crate::cards::is_sentence_helper_tag(tag.as_str(), "revealed")
        )
    {
        return "the two spells have the same mana value".to_string();
    }
    // "then you draw a card if an opponent created a token this way" (Lucy
    // MacLean): the created set, partitioned by who owns each token.
    if !negated
        && let Condition::ValueComparison { left, operator, right } = result_condition
        && *operator == crate::effect::ValueComparisonOperator::GreaterThanOrEqual
        && right.unhinted() == &Value::Fixed(1)
        && let Value::PriorEffectMetric { query, .. } = left.unhinted()
        && query.action.is_none()
        && query.source == crate::effect::EffectMetricSource::AffectedObjects
        && query.metric == crate::effect::EffectMetric::Count
        && query.player.is_none()
        && query.counter_type.is_none()
        && let Some(filter) = query.filter.as_ref()
        && filter.token
        && let Some(owner) = filter.owner.as_ref()
        && let Some(owner_text) = match owner {
            PlayerFilter::Opponent => Some("an opponent"),
            PlayerFilter::You => Some("you"),
            _ => None,
        }
        && {
            let mut rest = filter.clone();
            rest.token = false;
            rest.owner = None;
            rest.union_surface = Default::default();
            rest == ObjectFilter::default()
        }
    {
        return format!("{owner_text} created a token this way");
    }
    // A completed draw's affected-card count, restricted to the drawing
    // player, supports the direct "draw N or more cards this way" clause.
    if !negated
        && let Condition::ValueComparison { left, operator, right } = result_condition
        && *operator == crate::effect::ValueComparisonOperator::GreaterThanOrEqual
        && let Value::Fixed(count) = right.unhinted()
        && *count > 0
        && let Value::PriorEffectMetric { query, .. } = left.unhinted()
        && query.action == Some(crate::effect::PriorEffectAction::Drawn)
        && query.source == crate::effect::EffectMetricSource::AffectedObjects
        && query.metric == crate::effect::EffectMetric::Count
        && query.player == Some(PlayerFilter::You)
        && query.counter_type.is_none() && query.original_destination.is_none()
        && !query.use_origin_memory && query.color_choice.is_none()
        && query.filter.as_ref().is_none_or(|filter| {
            let mut filter = filter.clone();
            filter.set_explicit_card_noun(false);
            filter == ObjectFilter::default()
        })
    {
        return format!("you draw {} or more cards this way",
            number_word(*count).unwrap_or_else(|| count.to_string()));
    }
    // "If you return a nonland card this way" (Vengeful Rebirth).
    if !negated
        && let Condition::ValueComparison { left, operator, right } = result_condition
        && *operator == crate::effect::ValueComparisonOperator::GreaterThanOrEqual
        && right.unhinted() == &Value::Fixed(1)
        && let Value::PriorEffectMetric { query, .. } = left.unhinted()
        && query.action == Some(crate::effect::PriorEffectAction::Returned)
        && query.source == crate::effect::EffectMetricSource::AffectedObjects
        && query.metric == crate::effect::EffectMetric::Count
        && query.player == Some(PlayerFilter::You)
        && query.counter_type.is_none()
        && let Some(filter) = query.filter.as_ref()
        && *filter != ObjectFilter::default()
    {
        return format!(
            "you return {} this way",
            with_indefinite_article(filter.describe().without_article())
        );
    }
    // "If it comes up heads, ..." after a single coin flip (Odds // Ends).
    if !negated
        && let Condition::ValueComparison { left, operator, right } = result_condition
        && matches!(
            (operator, right.unhinted()),
            (crate::effect::ValueComparisonOperator::GreaterThan, Value::Fixed(0))
                | (crate::effect::ValueComparisonOperator::GreaterThanOrEqual, Value::Fixed(1))
        )
        && let Value::PriorEffectMetric { query, .. } = left.unhinted()
        && query.counter_type.is_none()
        && query.filter.is_none()
    {
        match query.metric {
            crate::effect::EffectMetric::CoinHeads => return "it comes up heads".into(),
            crate::effect::EffectMetric::CoinTails => return "it comes up tails".into(),
            _ => {}
        }
    }
    if let Some(text) = describe_each_quality_control_condition(condition) {
        return text;
    }
    if let Some(attachment) = describe_attachment_state_disjunction(condition) {
        return attachment;
    }
    if let Some(compact) = describe_happily_ever_after_condition(condition) {
        return compact;
    }
    if let Some(threshold) = describe_instant_sorcery_graveyard_threshold(condition) {
        return threshold;
    }
    if let Some(threshold) = describe_nonbattlefield_graveyard_arrival_threshold(condition) {
        return threshold;
    }
    if let Some(control) = describe_each_global_greatest_power_control_condition(condition) {
        return control.to_string();
    }
    if let Some(control) = describe_a_global_greatest_power_control_condition(condition) {
        return control.to_string();
    }

    match condition {
        Condition::YouControl(filter) => {
            // Lieutenant wording: "if you control your commander".
            if filter.is_commander
                && filter.owner == Some(PlayerFilter::You)
                && filter.card_types.is_empty()
                && filter.subtypes.is_empty()
            {
                "you control your commander".to_string()
            } else {
                // "you control a 1/1 creature" (Lovestruck Beast): exact P/T
                // reads as the P/T shorthand.
                format!("you control {}", describe_object_filter_with_fixed_pt_shorthand(filter))
            }
        }
        Condition::OpponentControls(filter) => {
            format!("an opponent controls {}", filter.description())
        }
        Condition::PlayerControls { player, filter }
            if matches!(player, PlayerFilter::Any)
                && filter.attacking
                && filter.controller.is_none()
                && filter.tagged_constraints.is_empty() =>
        {
            // "If a Rat is attacking" (Charging Hooligan): any player's
            // attacking object is simply an attacking object.
            let mut described = filter.clone();
            described.attacking = false;
            format!(
                "{} is attacking",
                with_indefinite_article(described.describe().without_article())
            )
        }
        Condition::PlayerControls { player, filter } => {
            // "if they control a nonland, nonblack permanent" (Urborg
            // Stalker): the iterated player as the clause's player.
            let subject = if matches!(player, PlayerFilter::IteratedPlayer)
                && ironsmith_core::filter_model::iterated_player_reads_as_pronoun()
            {
                "they".to_string()
            } else {
                describe_player_filter(player)
            };
            if matches!(player, PlayerFilter::You) && filter.has_as_you_cast_this_turn_surface() {
                let mut described_filter = filter.clone();
                described_filter.set_as_you_cast_this_turn_surface(false);
                if described_filter.controller == Some(PlayerFilter::You) {
                    described_filter.controller = None;
                }
                return format!(
                    "you controlled {} as you cast this spell",
                    with_indefinite_article(strip_indefinite_article(
                        &described_filter.description()
                    ))
                );
            }
            if let Some(text) =
                describe_player_controls_other_than_source(player, filter, false)
            {
                return text;
            }
            if let Some(text) =
                describe_player_controls_only_implicit_tagged_object(player, filter, false)
            {
                return text;
            }
            // Lieutenant wording owns the controlled commander's ownership.
            if filter.is_commander
                && matches!(player, PlayerFilter::You)
                && filter.card_types.is_empty()
                && filter.subtypes.is_empty()
                && filter.owner == Some(PlayerFilter::You)
            {
                return "you control your commander".to_string();
            }
            if filter.is_commander
                && filter.card_types.is_empty()
                && filter.subtypes.is_empty()
                && filter.owner.is_none()
            {
                return that_player_condition_clause(
                    player,
                    ConditionVerb::Controls,
                    "a commander",
                    format!(
                        "{} {} a commander",
                        subject,
                        player_verb(&subject, "control", "controls")
                    ),
                );
            }
            if matches!(
                filter.zone,
                Some(
                    Zone::Graveyard
                        | Zone::Hand
                        | Zone::Library
                        | Zone::Exile
                        | Zone::Command
                )
            ) {
                let mut described_filter = filter.clone();
                if described_filter.owner.is_none() {
                    described_filter.owner = Some(player.clone());
                }
                return format!(
                    "{} {}",
                    filter.existential_there_is(),
                    with_indefinite_article(&described_filter.description())
                );
            }
            if is_owned_player_zone(filter.zone) {
                let object_text = with_indefinite_article(&describe_owned_player_zone_filter(
                    player, filter,
                ));
                return format!(
                    "{} {} {}",
                    subject,
                    player_verb(&subject, "have", "has"),
                    object_text
                );
            }
            if let Some(object_text) = describe_player_owned_and_controlled_object(player, filter) {
                return format!(
                    "{} both {} and {} {}",
                    subject,
                    player_verb(&subject, "own", "owns"),
                    player_verb(&subject, "control", "controls"),
                    object_text
                );
            }
            let mut described_filter = filter.clone();
            if described_filter
                .controller
                .as_ref()
                .is_some_and(|controller| controller == player)
            {
                described_filter.controller = None;
            }
            if described_filter.could_be_targeted_by.is_some() {
                let described =
                    described_filter.describe().without_article().to_string();
                let noun = pluralize_noun_phrase(&described);
                return format!(
                    "{} {} one or more {}",
                    subject,
                    player_verb(&subject, "control", "controls"),
                    noun
                );
            }
            let (_, _, plural_counter_subject) =
                described_filter.counter_requirement_surface();
            if plural_counter_subject {
                let described =
                    described_filter.describe().without_article().to_string();
                let noun = pluralize_noun_phrase(&described);
                return format!(
                    "{} {} one or more {}",
                    subject,
                    player_verb(&subject, "control", "controls"),
                    noun
                );
            }
            // "if you control an Employee, a Performer, or a Robot" (Done for
            // the Day): a bare union of three or more subtypes names each
            // alternative with its own article.
            if described_filter.subtypes.len() >= 3 {
                let mut bare = described_filter.clone();
                bare.subtypes.clear();
                if bare.zone == Some(Zone::Battlefield) {
                    bare.zone = None;
                }
                bare.union_surface = ObjectFilter::default().union_surface;
                if bare == ObjectFilter::default() {
                    // "if you control an outlaw" (Take the Fall): the outlaw
                    // batch (Assassin, Mercenary, Pirate, Rogue, Warlock) is
                    // one keyword-defined alternative (CR 700.13 / glossary).
                    let outlaw_pack = [
                        Subtype::Assassin,
                        Subtype::Mercenary,
                        Subtype::Pirate,
                        Subtype::Rogue,
                        Subtype::Warlock,
                    ];
                    let mut remaining = described_filter.subtypes.clone();
                    let mut alternatives = Vec::new();
                    if outlaw_pack
                        .iter()
                        .all(|subtype| remaining.contains(subtype))
                    {
                        alternatives.push("an outlaw".to_string());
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
                        alternatives.push("a sea monster".to_string());
                        remaining.retain(|subtype| !sea_monster_pack.contains(subtype));
                    }
                    alternatives.extend(
                        remaining
                            .iter()
                            .map(|subtype| with_indefinite_article(&subtype.to_string())),
                    );
                    return format!(
                        "{} {} {}",
                        subject,
                        player_verb(&subject, "control", "controls"),
                        join_with_or(&alternatives)
                    );
                }
            }
            let described = with_indefinite_article(described_filter.describe().without_article());
            format!(
                "{} {} {}",
                subject,
                player_verb(&subject, "control", "controls"),
                described
            )
        }
        Condition::PlayerHasAtLeast {
            player,
            filter,
            count,
        } => {
            let subject = describe_player_filter(player);
            if is_owned_player_zone(filter.zone) {
                let described =
                    strip_leading_article(&describe_owned_player_zone_filter(player, filter))
                        .to_string();
                let noun = pluralize_noun_phrase(&described);
                let count_text = small_number_word(*count)
                    .unwrap_or_else(|| count.to_string());
                return format!(
                    "{} {} {} or more {}",
                    subject,
                    player_verb(&subject, "have", "has"),
                    count_text,
                    noun
                );
            }
            let mut described_filter = filter.clone();
            if described_filter
                .controller
                .as_ref()
                .is_some_and(|controller| controller == player)
            {
                described_filter.controller = None;
            }
            // Exiled cards are counted by owner ("if they own three or more
            // exiled cards with hit counters on them", Etrata).
            if filter.zone == Some(Zone::Exile)
                && described_filter.controller.is_none()
                && described_filter.owner.is_none()
            {
                // The zone is stated once, as the leading "exiled".
                let mut cards = described_filter.clone();
                cards.zone = None;
                cards.set_explicit_card_noun(true);
                let described = cards.describe().without_article().to_string();
                let noun = pluralize_noun_phrase(&described);
                let count_text = small_number_word(*count).unwrap_or_else(|| count.to_string());
                return format!(
                    "{} {} {} or more exiled {}",
                    subject,
                    player_verb(&subject, "own", "owns"),
                    count_text,
                    noun
                );
            }
            if *count == 1
                && let Some(choice) =
                    describe_single_basic_land_subtype_choice(&described_filter)
            {
                return format!(
                    "{} {} {}",
                    subject,
                    player_verb(&subject, "control", "controls"),
                    choice
                );
            }
            let described = described_filter.describe().without_article().to_string();
            // "you control a Vampire": one or more is any.
            if *count == 1 {
                return format!(
                    "{} {} {}",
                    subject,
                    player_verb(&subject, "control", "controls"),
                    with_indefinite_article(&described)
                );
            }
            let noun = pluralize_noun_phrase(&described);
            let count_text = small_number_word(*count)
                .unwrap_or_else(|| count.to_string());
            if filter.has_count_at_least_surface() {
                return format!(
                    "{} {} at least {count_text} {noun}",
                    subject,
                    player_verb(&subject, "control", "controls"),
                );
            }
            that_player_condition_clause(
                player,
                ConditionVerb::Controls,
                &format!("{count_text} or more {noun}"),
                format!(
                    "{} {} {} or more {}",
                    subject,
                    player_verb(&subject, "control", "controls"),
                    count_text,
                    noun
                ),
            )
        }
        Condition::VoteOptionGetsMoreVotes(option) => {
            format!("{} gets more votes", option.to_ascii_lowercase())
        }
        Condition::SecretChoicesMatch => "the choices match".to_string(),
        Condition::VoteOptionGetsMoreVotesOrTied(option) => format!(
            "{} gets more votes or the vote is tied",
            option.to_ascii_lowercase()
        ),
        Condition::PlayerControlsExactly {
            player,
            filter,
            count,
        } => {
            let subject = describe_player_filter(player);
            if *count == 0 {
                if let Some(text) = describe_player_controls_other_than_source(player, filter, true) {
                    return text;
                }
                if let [constraint] = filter.tagged_constraints.as_slice()
                    && constraint.relation == crate::target::TaggedOpbjectRelation::IsTaggedObject
                {

                    if matches!(&filter.source_surface, Some(crate::target::SourceReferenceSurface::ThisPermanentType(noun)) if noun == "it") {
                        return format!("{subject} {} it", player_verb(&subject, "don't control", "doesn't control"));
                    }
                    let mut noun_filter = filter.clone();
                    noun_filter.tagged_constraints.clear();
                    if noun_filter.controller.as_ref() == Some(player) {
                        noun_filter.controller = None;
                    }
                    let described = noun_filter.description();
                    let noun = pluralize_noun_phrase(strip_indefinite_article(&described));
                    return format!("{subject} {} none of those {noun}", player_verb(&subject, "control", "controls"));
                }
                // No objects outside one color is the same universal
                // predicate as the existing negated-existence form.
                if *player == PlayerFilter::You && filter.excluded_colors.count() == 1
                    && matches!(filter.zone, None | Some(Zone::Battlefield))
                    && matches!(filter.controller, None | Some(PlayerFilter::You))
                {
                    return describe_condition(&Condition::Not(Box::new(
                        Condition::PlayerControls { player: player.clone(), filter: filter.clone() },
                    )));
                }
                let mut described_filter = filter.clone();
                if described_filter
                    .controller
                    .as_ref()
                    .is_some_and(|controller| controller == player)
                {
                    described_filter.controller = None;
                }
                let described = described_filter.description();
                let object_text =
                    pluralize_noun_phrase(strip_indefinite_article(&described)).to_string();
                return format!(
                    "{} {} no {}",
                    subject,
                    player_verb(&subject, "control", "controls"),
                    object_text
                );
            }
            if is_owned_player_zone(filter.zone) {
                let described =
                    strip_leading_article(&describe_owned_player_zone_filter(player, filter))
                        .to_string();
                let noun = if *count == 1 {
                    described
                } else {
                    pluralize_noun_phrase(&described)
                };
                let count_text = small_number_word(*count)
                    .unwrap_or_else(|| count.to_string());
                return format!(
                    "{} {} exactly {} {}",
                    subject,
                    player_verb(&subject, "have", "has"),
                    count_text,
                    noun
                );
            }
            let mut described_filter = filter.clone();
            if described_filter
                .controller
                .as_ref()
                .is_some_and(|controller| controller == player)
            {
                described_filter.controller = None;
            }
            let described = described_filter.describe().without_article().to_string();
            let noun = if *count == 1 {
                described
            } else {
                pluralize_noun_phrase(&described)
            };
            let count_text = small_number_word(*count)
                .unwrap_or_else(|| count.to_string());
            format!(
                "{} {} exactly {} {}",
                subject,
                player_verb(&subject, "control", "controls"),
                count_text,
                noun
            )
        }
        Condition::PlayerHasAtLeastWithDifferentPowers {
            player,
            filter,
            count,
        } => {
            let subject = describe_player_filter(player);
            let mut described_filter = filter.clone();
            if described_filter
                .controller
                .as_ref()
                .is_some_and(|controller| controller == player)
            {
                described_filter.controller = None;
            }
            let described = described_filter.describe().without_article().to_string();
            let noun = pluralize_noun_phrase(&described);
            let count_text = small_number_word(*count)
                .unwrap_or_else(|| count.to_string());
            format!(
                "{} {} {} or more {} with different powers",
                subject,
                player_verb(&subject, "control", "controls"),
                count_text,
                noun
            )
        }
        Condition::PlayerControlsBasicLandTypesAmongLandsOrMore { player, count } => {
            let subject = describe_player_filter(player);
            let verb = player_verb(&subject, "control", "controls");
            let count_text = small_number_word(*count)
                .unwrap_or_else(|| count.to_string());
            format!(
                "there are {} or more basic land types among lands {} {}",
                count_text, subject, verb
            )
        }
        Condition::PlayerHasCardTypesInGraveyardOrMore { player, count } => {
            let count_text = small_number_word(*count)
                .unwrap_or_else(|| count.to_string());
            format!(
                "there are {} or more card types among cards in {}",
                count_text,
                describe_card_type_graveyard_scope(player)
            )
        }
        Condition::PlayerControlsMost { player, filter } => {
            let controller = describe_player_filter(player);
            let mut described_filter = filter.clone();
            if described_filter
                .controller
                .as_ref()
                .is_some_and(|filter_controller| filter_controller == player)
            {
                described_filter.controller = None;
            }
            let mut subject = described_filter.describe().without_article().to_string();
            if !subject.ends_with('s') {
                subject.push('s');
            }
            format!(
                "{} {} the most {}",
                controller,
                player_verb(&controller, "control", "controls"),
                subject
            )
        }
        Condition::PlayerControlsMoreThanEachOtherPlayer { player, filter } => {
            let controller = describe_player_filter(player);
            let mut described_filter = filter.clone();
            if described_filter
                .controller
                .as_ref()
                .is_some_and(|filter_controller| filter_controller == player)
            {
                described_filter.controller = None;
            }
            let mut subject = described_filter.describe().without_article().to_string();
            if !subject.ends_with('s') {
                subject.push('s');
            }
            format!(
                "{} {} more {} than each other player",
                controller,
                player_verb(&controller, "control", "controls"),
                subject
            )
        }
        Condition::PlayerControlsMoreThanYou { player, filter } => {
            let controller = describe_player_filter(player);
            let mut described_filter = filter.clone();
            if described_filter
                .controller
                .as_ref()
                .is_some_and(|filter_controller| filter_controller == player)
            {
                described_filter.controller = None;
            }
            let mut subject = described_filter.describe().without_article().to_string();
            if !subject.ends_with('s') {
                subject.push('s');
            }
            format!(
                "{} {} more {} than you",
                controller,
                player_verb(&controller, "control", "controls"),
                subject
            )
        }
        Condition::AnOpponentControlsMoreThanPlayer { player, filter } => {
            let compared_player = describe_player_filter(player);
            let described_filter = filter.clone();
            let mut subject = described_filter.describe().without_article().to_string();
            if !subject.ends_with('s') {
                subject.push('s');
            }
            if compared_player == "you" {
                format!("an opponent controls more {subject} than you do")
            } else {
                format!("an opponent controls more {subject} than {compared_player} does")
            }
        }
        Condition::AnOpponentHasFewerThanPlayer { player, filter } => {
            let compared_player = describe_player_filter(player);
            let subject = if filter.zone == Some(Zone::Graveyard)
                && filter.card_types == [CardType::Creature]
                && filter.subtypes.is_empty()
            {
                "creature cards in their graveyard".to_string()
            } else {
                let mut subject = filter.describe().without_article().to_string();
                if !subject.ends_with('s') {
                    subject.push('s');
                }
                subject
            };
            if compared_player == "you" {
                format!("an opponent has fewer {subject} than you do")
            } else {
                format!("an opponent has fewer {subject} than {compared_player} does")
            }
        }
        Condition::PlayerLifeAtMostHalfStartingLifeTotal { player } => {
            let subject = if *player == PlayerFilter::You {
                "your".to_string()
            } else {
                format!("{}'s", describe_player_filter(player))
            };
            format!(
                "{subject} life total is less than or equal to half {} starting life total",
                describe_possessive_player_filter(player)
            )
        }
        Condition::PlayerLifeLessThanHalfStartingLifeTotal { player } => {
            let subject = if *player == PlayerFilter::You {
                "your".to_string()
            } else {
                format!("{}'s", describe_player_filter(player))
            };
            // The second possessive refers back to the same player: "an
            // opponent's life total is less than half their starting life
            // total" (Anya, Merciless Angel).
            let starting = if *player == PlayerFilter::You {
                describe_possessive_player_filter(player)
            } else {
                "their".to_string()
            };
            format!("{subject} life total is less than half {starting} starting life total")
        }
        Condition::PlayerHasLessLifeThanYou { player } => {
            if *player == PlayerFilter::Opponent {
                "you have more life than an opponent".to_string()
            } else {
                format!("{} has less life than you", describe_player_filter(player))
            }
        }
        Condition::PlayerHasMoreLifeThanYou { player } => {
            format!("{} has more life than you", describe_player_filter(player))
        }
        Condition::PlayerHasMoreLifeThanAnotherOpponent { player } => {
            let subject = if *player == PlayerFilter::Defending {
                "that opponent".to_string()
            } else {
                describe_player_filter(player)
            };
            format!("{subject} has more life than another of your opponents")
        }
        Condition::PlayerHasNoOpponentWithMoreLifeThan { player } => {
            format!(
                "no opponent has more life than {}",
                describe_player_filter(player)
            )
        }
        Condition::PlayerHasMoreLifeThanEachOtherPlayer { player } => {
            if *player == PlayerFilter::You {
                return "you have more life than each other player".to_string();
            }
            format!(
                "{} has more life than each other player",
                describe_player_filter(player)
            )
        }
        Condition::PlayerWasMonarchAtTurnStart {player} => format!("{} {} the monarch as the turn began",describe_player_filter(player),if *player==PlayerFilter::You {"were"}else{"was"}),
        Condition::PlayerIsYou { player } => {
            format!("{} is you", describe_player_filter(player))
        }
        Condition::PlayerIsMonarch { player } => {
            let subject = describe_player_filter(player);
            if subject == "you" {
                "you're the monarch".to_string()
            } else {
                format!("{subject} is the monarch")
            }
        }
        Condition::PlayerHasInitiative { player } => {
            let subject = describe_player_filter(player);
            format!("{} {} the initiative", subject, player_verb(&subject, "have", "has"))
        }
        Condition::PlayerNamedActionHistory { player, label, window, minimum, minimum_amount } => {
            let subject = describe_player_filter(player);
            let suffix = if *minimum == 1 { String::new() } else { format!(" at least {minimum} times") };
            let amount = if *minimum_amount == 0 { String::new() } else { format!(" with an amount of {minimum_amount} or more") };
            let window = window.surface();
            format!("{subject} {} performed the {label} action{amount} {window}{suffix}", player_verb(&subject, "have", "has"))
        }
        Condition::PlayerHasDesignation { player, designation } => {
            let subject = describe_player_filter(player);
            format!("{} {} in {} {}", subject, player_verb(&subject, "are", "is"), if subject == "you" { "your" } else { "their" }, designation)
        }
        Condition::PlayerHasEnduringStory { player } => {
            let subject = describe_player_filter(player);
            format!(
                "{} {} an enduring story",
                subject,
                player_verb(&subject, "have", "has")
            )
        }
        Condition::PlayerHasCitysBlessing { player } => {
            let subject = describe_player_filter(player);
            format!(
                "{} {} the city's blessing",
                subject,
                player_verb(&subject, "have", "has")
            )
        }
        Condition::PlayerCommittedCrimeThisTurn { player } => {
            let subject = describe_player_filter(player);
            if matches!(player, PlayerFilter::You) {
                "you've committed a crime this turn".to_string()
            } else {
                format!(
                    "{} {} committed a crime this turn",
                    subject,
                    player_verb(&subject, "have", "has")
                )
            }
        }
        Condition::PlayerRolledResultThisTurn { player, result } => {
            format!(
                "{} a {result} this turn",
                history_subject_did(player, &describe_player_filter(player), "rolled")
            )
        }
        Condition::PlayerCompletedDungeon {
            player,
            dungeon_name,
        } => match dungeon_name {
            Some(name) => format!("{} completed {}", describe_player_filter(player), name),
            // Oracle words the completion in the present perfect: "if
            // you've completed a dungeon" (White Plume Adventurer).
            None if *player == PlayerFilter::You => "you've completed a dungeon".to_string(),
            None => format!("{} completed a dungeon", describe_player_filter(player)),
        },
        Condition::PlayerRemovedDraftCardMatching {
            player,
            filter,
            with_cards_named,
        } => {
            let subject = describe_player_filter(player);
            let removed = format!("{} {}", subject, player_verb(&subject, "removed", "removed"));
            format!(
                "{removed} {} from the draft with cards named {with_cards_named}",
                with_indefinite_article(&filter.description())
            )
        }
        Condition::LifeTotalOrLess(n) => format!("you have {n} or less life"),
        Condition::LifeTotalOrGreater(n) => format!("you have {n} or more life"),
        Condition::CardsInHandOrMore(n) => {
            let count = number_word(*n).unwrap_or_else(|| n.to_string());
            condition_clause(
                ConditionSubject::You,
                ConditionVerb::Have,
                &format!("{count} or more cards in hand"),
            )
        }
        Condition::PlayerCardsInHandOrMore { player, count } => {
            let subject = describe_player_filter(player);
            let count_text = number_word(*count).unwrap_or_else(|| count.to_string());
            if *player == PlayerFilter::You {
                return condition_clause(
                    ConditionSubject::You,
                    ConditionVerb::Have,
                    &format!("{count_text} or more cards in hand"),
                );
            }
            format!(
                "{} {} {} or more cards in hand",
                subject,
                player_verb(&subject, "have", "has"),
                count_text
            )
        }
        Condition::PlayerCardsInHandOrFewer { player, count } => {
            let subject = describe_player_filter(player);
            if *player == PlayerFilter::You {
                let count_text = number_word(*count).unwrap_or_else(|| count.to_string());
                return condition_clause(
                    ConditionSubject::You,
                    ConditionVerb::Have,
                    &if *count == 0 {
                        "no cards in hand".to_string()
                    } else {
                        format!("{count_text} or fewer cards in hand")
                    },
                );
            }
            if *count == 0 {
                return format!(
                    "{} {} no cards in hand",
                    subject,
                    player_verb(&subject, "have", "has")
                );
            }
            let count_text = number_word(*count).unwrap_or_else(|| count.to_string());
            format!(
                "{} {} {} or fewer cards in hand",
                subject,
                player_verb(&subject, "have", "has"),
                count_text
            )
        }
        Condition::PlayerCardsInHandAtTurnStartOrMore { player, count } => {
            let subject = describe_player_filter(player);
            let turn_start = if crate::compiled_text::turn_start_is_stated() {
                ""
            } else {
                " at the beginning of this turn"
            };
            if *count == 1 {
                return format!("{subject} had a card in hand{turn_start}");
            }
            let count_text = number_word(*count).unwrap_or_else(|| count.to_string());
            format!(
                "{} had {} or more cards in hand{turn_start}",
                subject, count_text
            )
        }
        Condition::PlayerCardsInHandAtTurnStartOrFewer { player, count } => {
            let subject = describe_player_filter(player);
            if *count == 0 {
                return format!(
                    "{} had no cards in hand at the beginning of this turn",
                    subject
                );
            }
            let count_text = number_word(*count).unwrap_or_else(|| count.to_string());
            format!(
                "{} had {} or fewer cards in hand at the beginning of this turn",
                subject, count_text
            )
        }
        Condition::PlayerHasMoreCardsInHandThanYou { player } => {
            format!(
                "{} has more cards in hand than you",
                describe_player_filter(player)
            )
        }
        // Oracle compares "you" against "each opponent".
        Condition::PlayerHasMoreCardsInHandThanEachOtherPlayer {
            player: PlayerFilter::You,
        } => "you have more cards in hand than each opponent".to_string(),
        Condition::PlayerHasMoreCardsInHandThanEachOtherPlayer { player } => {
            let subject = describe_player_filter(player);
            let verb = player_verb(&subject, "have", "has");
            format!("{subject} {verb} more cards in hand than each other player")
        }
        Condition::PlayerHasPoisonCountersOrMore { player, count } => {
            let subject = describe_player_filter(player);
            let count_text =
                small_number_word(*count).unwrap_or_else(|| count.to_string());
            that_player_condition_clause(
                player,
                ConditionVerb::Has,
                &format!("{count_text} or more poison counters"),
                format!(
                    "{} {} {} or more poison counters",
                    subject,
                    player_verb(&subject, "have", "has"),
                    count_text
                ),
            )
        }
        Condition::PlayerHasCountersOrMore {
            player,
            counter_type,
            count,
        } => format!(
            "{} has {} or more {} counters",
            describe_player_filter(player),
            count,
            counter_type.description()
        ),
        Condition::YouHaveCardInHandMatching(filter) => {
            let object_text = with_indefinite_article(&filter.description());
            format!("you have {object_text} in hand")
        }
        Condition::TopCardOfYourLibraryMatches(filter) => {
            // The zone is implied by "the top card of your library".
            let mut card = filter.clone();
            if card.zone == Some(Zone::Library) && card.owner.is_none() {
                card.zone = None;
                card.set_explicit_card_noun(true);
            }
            let object_text = with_indefinite_article(&card.description());
            format!("the top card of your library is {object_text}")
        }
        Condition::YourTurn => "it's your turn".to_string(),
        Condition::CurrentTurnIsExtra => "it's an extra turn".to_string(),
        Condition::YourFirstTurnsOfTheGameOrFewer(3) => {
            "it's your first, second, or third turn of the game".to_string()
        }
        Condition::YourFirstTurnsOfTheGameOrFewer(count) => {
            format!("it's one of your first {count} turns of the game")
        }
        Condition::CreatureDiedThisTurn => "a creature died this turn".to_string(),
        Condition::CreatureDiedThisTurnOrMore(1) => {
            "one or more creatures died this turn".to_string()
        }
        Condition::CreatureDiedThisTurnOrMore(count) => {
            format!("{count} or more creatures died this turn")
        }
        Condition::CreatureDealtDamageBySourceDiedThisTurn {
            victim,
            damager,
            count,
        } => {
            let mut object_filter = victim.clone();
            object_filter.zone = None;
            let object_description = object_filter.describe();
            let object = object_description.without_article();
            let subject = if *count <= 1 {
                with_indefinite_article(object)
            } else {
                let count_text = small_number_word(*count).unwrap_or_else(|| count.to_string());
                format!("{count_text} or more {}", pluralize_noun_phrase(object))
            };
            let source = match damager {
                DamagedBySource::ThisCreature => "this creature",
                DamagedBySource::EquippedCreature => "equipped creature",
                DamagedBySource::EnchantedCreature => "enchanted creature",
            };
            format!("{subject} dealt damage by {source} this turn died")
        }
        Condition::CreatureCardPutIntoYourGraveyardThisTurn => {
            "a creature card was put into your graveyard from anywhere this turn".to_string()
        }
        Condition::CastSpellThisTurn => "a spell was cast this turn".to_string(),
        Condition::PlayerCastSpellsThisTurnOrMore { player, count } => {
            let subject = describe_player_filter(player);
            let count_text =
                small_number_word(*count).unwrap_or_else(|| count.to_string());
            if matches!(player, PlayerFilter::You) {
                return format!("you've cast {count_text} or more spells this turn");
            }
            format!(
                "{} {} cast {} or more spells this turn",
                subject,
                player_verb(&subject, "have", "has"),
                count_text
            )
        }
        Condition::AttackedThisTurn => "you attacked this turn".to_string(),
        Condition::AttackedWithNOrMoreCreaturesThisTurn(count) => format!(
            "you attacked with {} or more creatures this turn",
            number_word(*count as i32).unwrap_or_else(|| count.to_string())
        ),
        Condition::AttackedWithTotalPowerAtLeastThisCombat(power) => format!(
            "you attacked with creatures with total power {power} or greater this combat"
        ),
        Condition::OpponentLostLifeThisTurn => "an opponent lost life this turn".to_string(),
        Condition::AnyPlayerLostLifeThisTurnOrMore { count } => {
            format!("a player lost {count} or more life this turn")
        }
        Condition::AnyPlayerWasDealtCombatDamageThisTurnOrMore { count } => {
            format!("a player was dealt {count} or more combat damage this turn")
        }
        Condition::OpponentWasDealtDamageThisTurn => {
            "an opponent was dealt damage this turn".to_string()
        }
        Condition::OpponentWasDealtDamageThisTurnOrMore(count) => {
            format!("an opponent was dealt {count} or more damage this turn")
        }
        Condition::PermanentLeftBattlefieldThisTurn => {
            "a permanent left the battlefield this turn".to_string()
        }
        Condition::NonlandPermanentLeftBattlefieldThisTurn => {
            "a nonland permanent left the battlefield this turn".to_string()
        }
        Condition::SpellWasWarpedThisTurn => "a spell was warped this turn".to_string(),
        Condition::PermanentLeftBattlefieldUnderYourControlThisTurn { surface } => match surface {
            crate::effect::PermanentLeftBattlefieldControlSurface::LeftUnderYourControl => {
                "a permanent left the battlefield under your control this turn".to_string()
            }
            crate::effect::PermanentLeftBattlefieldControlSurface::YouControlledLeft => {
                "a permanent you controlled left the battlefield this turn".to_string()
            }
        },
        Condition::ObjectEnteredBattlefieldThisTurn(filter) => {
            let mut object_filter = filter.clone();
            object_filter.zone = None;
            let controller = object_filter.controller.take();
            let object = with_indefinite_article(object_filter.describe().without_article());
            if let Some(controller) = controller {
                if filter.has_you_had_entry_surface() {
                    format!(
                        "you had {object} enter the battlefield under {} control this turn",
                        describe_possessive_player_filter(&controller)
                    )
                } else {
                    format!(
                        "{object} entered the battlefield under {} control this turn",
                        describe_possessive_player_filter(&controller)
                    )
                }
            } else {
                format!("{object} entered the battlefield this turn")
            }
        }
        Condition::ObjectEnteredBattlefieldLastTurn(filter) => {
            let mut object_filter = filter.clone();
            object_filter.zone = None;
            let controller = object_filter.controller.take();
            let object = with_indefinite_article(object_filter.describe().without_article());
            if let Some(controller) = controller {
                if filter.has_you_had_entry_surface() {
                    format!(
                        "you had {object} enter the battlefield under {} control last turn",
                        describe_possessive_player_filter(&controller)
                    )
                } else {
                    format!(
                        "{object} entered the battlefield under {} control last turn",
                        describe_possessive_player_filter(&controller)
                    )
                }
            } else {
                format!("{object} entered the battlefield last turn")
            }
        }
        Condition::ObjectPutIntoGraveyardFromBattlefieldThisTurn(filter) => {
            let mut object_filter = filter.clone();
            object_filter.zone = None;
            let destination = match object_filter.owner.take() {
                Some(PlayerFilter::You) => "your graveyard",
                _ => "a graveyard",
            };
            let object = with_indefinite_article(strip_leading_article(
                &ironsmith_core::filter_model::with_past_tense_control(|| {
                    object_filter.description()
                }),
            ));
            format!("{object} was put into {destination} from the battlefield this turn")
        }
        Condition::SourceWasCast => "you cast it".to_string(),
        Condition::ThisSpellWasCastAtSorceryTiming => {
            "a sorcery could have been cast at the time you cast this spell".to_string()
        }
        Condition::ThisSpellEscaped => "this spell escaped".to_string(),
        Condition::ThisSpellWasCastFromZone(zone) => {
            if *zone == Zone::Hand {
                return "you cast it from your hand".to_string();
            }
            let zone_text = match zone {
                Zone::Graveyard => "a graveyard".to_string(),
                Zone::Exile => "exile".to_string(),
                _ => format!("the {}", zone.name()),
            };
            format!("this spell was cast from {zone_text}")
        }
        Condition::ThisSpellWasForetold => condition_clause(ConditionSubject::Source("this spell".to_string()), ConditionVerb::Was, "foretold"),
        Condition::ThisSpellWasCastFromNonHand => {
            condition_clause(ConditionSubject::Source("this spell".to_string()), ConditionVerb::Was, "cast from anywhere other than your hand")
        }
        Condition::PlayerTappedLandForManaThisTurn { player } => {
            format!(
                "{} tapped a land for mana this turn",
                describe_player_filter(player)
            )
        }
        Condition::PlayerPaidOrLostEnergyThisTurnOrMore { player, count } => {
            let subject = describe_player_filter(player);
            let subject = if subject == "you" { "you've".to_string() } else { format!("{subject} has") };
            format!("{subject} paid or lost {count} or more {{E}} this turn")
        }
        Condition::PlayerGainedLifeThisTurnOrMore { player, count } => {
            if *count <= 1 {
                format!("{} gained life this turn", describe_player_filter(player))
            } else {
                format!(
                    "{} gained {} or more life this turn",
                    describe_player_filter(player),
                    count
                )
            }
        }
        Condition::YouChoseAnotherRingBearer => "you chose a creature other than this creature as your Ring-bearer".into(),
        Condition::SourceIsRingBearer { player } => condition_clause(
            ConditionSubject::Source("this creature".to_string()),
            ConditionVerb::Is,
            &format!("{} Ring-bearer", describe_possessive_player_filter(player)),
        ),
        Condition::PlayerSpentManaToCastSpellsThisTurnAtLeast { player, amount } => format!(
            "{} spent at least {} mana to cast spells this turn", describe_player_filter(player), amount),
        Condition::PlayerRingTemptedThisGameOrMore { player, count } => {
            let count_text = small_number_word(*count).unwrap_or_else(|| count.to_string());
            format!(
                "the Ring has tempted {} {count_text} or more times this game",
                describe_player_filter(player)
            )
        }
        Condition::PlayerHadLandEnterBattlefieldThisTurn { player } => {
            format!(
                "{} had a land enter the battlefield under {} control this turn",
                describe_player_filter(player),
                describe_possessive_player_filter(player)
            )
        }
        Condition::PlayerDescendedThisTurn { player } => {
            format!("{} descended this turn", describe_player_filter(player))
        }
        Condition::NoSpellsWereCastLastTurn => "no spells were cast last turn".to_string(),
        Condition::ItIsNight => "it's night".to_string(),
        Condition::InEndingPhase => "it's an ending phase".to_string(),
        Condition::InCombatPhase => "it's a combat phase".to_string(),
        Condition::FirstCombatPhaseOfTurn => "it's the first combat phase of the turn".to_string(),
        Condition::FirstEndStepOfTurn => "it's the first end step of the turn".to_string(),
        Condition::ActivePlayersFirstTurn => "it is the active player’s first turn".to_string(),
        Condition::FirstUpkeepStepOfTurn => "it's the first upkeep of the turn".to_string(),
        Condition::SecondMainPhaseOfTurn => "it's the second main phase of the turn".to_string(),
        Condition::FirstMainPhaseOfTurn => "it's the first main phase of the turn".to_string(),
        Condition::SourceControllersMainPhase => "it's your main phase".to_string(),
        Condition::SourceControllersCombatPhase => "it's your combat phase".to_string(),
        Condition::SourceControllersEndStep => "during your end step".to_string(),
        Condition::SourceControllersUntapStep => "during your untap step".to_string(),
        Condition::SourceStartedTurnUntapped => format!("{this_perm} started the turn untapped", this_perm = ironsmith_core::filter_model::this_perm()).to_string(),
        Condition::OpponentsEndStep => "during each opponent's end step".to_string(),
        Condition::SpellsWereCastLastTurnOrMore(count) => {
            let count_text = small_number_word(*count)
                .unwrap_or_else(|| count.to_string());
            format!("{count_text} or more spells were cast last turn")
        }
        Condition::TargetIsTapped => "the target is tapped".to_string(),
        Condition::TargetIsBlocked => "the target is blocked".to_string(),
        Condition::TargetWasKicked => "the target spell was kicked".to_string(),
        Condition::TargetPaidLabel(label) => {
            format!("that object was cast for its {} cost", label.display_label().to_ascii_lowercase())
        }
        Condition::TriggeringSpellWasKicked => "that spell was kicked".to_string(),
        // "As this creature enters, if it was kicked, ..." (Monstrous
        // War-Leech): the entering permanent is the spell that was kicked.
        Condition::ThisSpellWasKicked if entering_source_reads_as_it() => {
            condition_clause(ConditionSubject::It, ConditionVerb::Was, "kicked")
        }
        Condition::ThisSpellWasKicked => condition_clause(ConditionSubject::Source("this spell".to_string()), ConditionVerb::Was, "kicked"),
        Condition::NamedPaymentOutcome {label,paid,payer}=>{
            let status=if *paid {"paid"}else{"not paid"};
            match payer {Some(player)=>format!("the {label} payment was {status} by {}",player.description()),None=>format!("the {label} payment was {status}")}
        },
        Condition::ThisSpellPaidLabel(label) => {
            if label.requires_current_turn() {
                let mut unrestricted = label.clone();
                unrestricted.payment_window = Default::default();
                return format!("{} this turn", describe_condition(&Condition::ThisSpellPaidLabel(unrestricted)));
            }
            if let crate::cost::OptionalCostKind::AlternativeCast(reference) = &label.kind {
                return match reference.surface() {
                    ironsmith_core::AlternativeCostReferenceSurface::ManaCost => format!(
                        "the {} cost was paid",
                        reference.mana_cost_text().unwrap_or("alternative")
                    ),
                    ironsmith_core::AlternativeCostReferenceSurface::NamedCost
                        if matches!(
                            reference.method_name().to_ascii_lowercase().as_str(),
                            "web-slinging"
                        ) =>
                    {
                        format!(
                            "it was cast using {}",
                            reference.method_name().to_ascii_lowercase()
                        )
                    }
                    ironsmith_core::AlternativeCostReferenceSurface::NamedCost => format!(
                        "{}'s {} cost was paid",
                        label.owner_surface.phrase(),
                        reference.method_name().to_ascii_lowercase()
                    ),
                    ironsmith_core::AlternativeCostReferenceSurface::ThatCost => {
                        "that cost was paid".to_string()
                    }
                };
            }
            if label.kind == crate::cost::OptionalCostKind::CollectEvidence {
                return "evidence was collected".to_string();
            }
            if label.kind == crate::cost::OptionalCostKind::Behold {
                return label.discriminator.as_deref().map_or_else(
                    || "this spell's behold cost was paid".to_string(),
                    |subtype| format!("{} was beheld", with_indefinite_article(subtype)),
                );
            }
            if label.kind == crate::cost::OptionalCostKind::Gift {
                return "the gift was promised".to_string();
            }
            if label.kind == crate::cost::OptionalCostKind::Bargain {
                return condition_clause(ConditionSubject::Source("this spell".to_string()), ConditionVerb::Was, "bargained");
            }
            if label.kind == crate::cost::OptionalCostKind::Teamwork {
                return condition_clause(ConditionSubject::Source("this spell".to_string()), ConditionVerb::Was, "cast using teamwork");
            }
            if let Some(cost) = label.strip_prefix("Kicker ") {
                return format!("it was kicked with its {cost} kicker");
            }
            if label.eq_ignore_ascii_case("tribute") {
                return "tribute was paid".to_string();
            }
            if label.eq_ignore_ascii_case("CastDuringYourMainPhase") {
                return "you cast this spell during your main phase".to_string();
            }
            if label.eq_ignore_ascii_case("CastAtSorceryTiming") {
                return "a sorcery could have been cast at the time you cast this spell".to_string();
            }
            if matches!(
                label.to_ascii_lowercase().as_str(),
                "web-slinging"
            ) {
                return format!("it was cast using {}", label.to_ascii_lowercase());
            }
            // "If this creature's emerge cost was paid" keeps its authored
            // owner (Adipose Offspring).
            format!(
                "{}'s {} cost was paid",
                label.owner_surface.phrase(),
                label.to_ascii_lowercase()
            )
        }
        Condition::YouHaveFullParty => "you have a full party".to_string(),
        Condition::ThisSpellCastOrderThisGame(1) => condition_clause(ConditionSubject::Source("this spell".to_string()), ConditionVerb::Is, "the first spell you've cast this game"),
        Condition::ThisSpellCastOrderThisGame(order) => format!("this spell is spell number {order} you've cast this game"),
        Condition::TargetSpellCastOrderThisTurn(2) => {
            "the target spell was the second spell cast this turn".to_string()
        }
        Condition::TargetSpellCastOrderThisTurn(order) => {
            format!("the target spell was spell number {order} cast this turn")
        }
        Condition::TargetSpellControllerIsPoisoned => {
            "the target spell's controller is poisoned".to_string()
        }
        Condition::TargetSpellManaSpentToCastAtLeast { amount, symbol } => {
            let amount_text = small_number_word(*amount).unwrap_or_else(|| amount.to_string());
            if let Some(symbol) = symbol {
                format!(
                    "at least {amount_text} {} mana was spent to cast the target spell",
                    describe_mana_symbol(*symbol)
                )
            } else {
                format!("at least {amount_text} mana was spent to cast the target spell")
            }
        }
        Condition::TriggeringSpellManaSpentToCastAtLeast { amount, symbol } => {
            let amount_text = small_number_word(*amount).unwrap_or_else(|| amount.to_string());
            if let Some(symbol) = symbol {
                if *amount == 1 {
                    format!("{} was spent to cast it", describe_mana_symbol(*symbol))
                } else {
                    // Adamant-style oracle keeps "at least three white mana".
                    format!(
                        "at least {amount_text} {} mana was spent to cast it",
                        describe_mana_symbol(*symbol)
                    )
                }
            } else {
                format!("at least {amount_text} mana was spent to cast it")
            }
        }
        Condition::ColoredManaSpentToCastThisSpellAtLeast(amount) => {
            if *amount == 1 {
                "colored mana was spent to cast this spell".to_string()
            } else {
                format!("at least {amount} colored mana was spent to cast this spell")
            }
        }
        Condition::TriggeringSpellColoredManaSpentToCastAtLeast(amount) => {
            if *amount == 1 {
                "colored mana was spent to cast it".to_string()
            } else {
                format!("at least {amount} colored mana was spent to cast it")
            }
        }
        Condition::YouControlMoreCreaturesThanTargetSpellController => {
            "you control more creatures than the target spell's controller".to_string()
        }
        // The target's power is at least every other creature's (Getaway
        // Glamer): "no other creature has greater power".
        Condition::TargetHasGreatestPowerAmongCreatures => {
            "no other creature has greater power".to_string()
        }
        Condition::TargetManaValueLteColorsSpentToCastThisSpell => {
            "the target's mana value is less than or equal to the number of colors of mana spent to cast this spell".to_string()
        }
        Condition::EnchantedPermanentAttackedThisTurn => {
            "enchanted creature attacked this turn".to_string()
        }
        Condition::EnchantedPermanentAttackedOrBlockedSinceLastUpkeep => {
            "enchanted creature attacked or blocked since your last upkeep".to_string()
        }
        Condition::SourceBlockedOrBecameBlockedSinceLastUpkeep => {
            "this creature has blocked or been blocked since your last upkeep".to_string()
        }
        Condition::SourceIsTapped => condition_clause(ConditionSubject::Source(ironsmith_core::filter_model::this_src().to_string()), ConditionVerb::Is, "tapped"),
        Condition::SourceIsSaddled => condition_clause(ConditionSubject::Source(ironsmith_core::filter_model::this_src().to_string()), ConditionVerb::Is, "saddled"),
        Condition::SourceCrewedByExactly { count, filter } => {
            let count_text = small_number_word(*count).unwrap_or_else(|| count.to_string());
            let filter_text = if *count == 1 {
                filter.description()
            } else {
                pluralize_noun_phrase(&filter.description())
            };
            condition_clause(
                ConditionSubject::Source(ironsmith_core::filter_model::this_src().to_string()),
                ConditionVerb::Was,
                &format!("crewed by exactly {count_text} {filter_text}"),
            )
        }
        Condition::SourceDevouredCreaturesOrMore(count) => {
            if *count == 1 {
                format!("{this_src} devoured a creature", this_src = ironsmith_core::filter_model::this_src()).to_string()
            } else {
                format!("{this_src} devoured {count} or more creatures", this_src = ironsmith_core::filter_model::this_src())
            }
        }
        Condition::SourceIsFaceDown => condition_clause(ConditionSubject::Source(ironsmith_core::filter_model::this_src().to_string()), ConditionVerb::Is, "transformed"),
        Condition::SourceMatches(filter) => {
            // "unless it was unattached from a Ninja" (Shuriken): the granted
            // ability's source named as the object it was unattached from.
            if filter.has_unattached_from_reference() {
                let mut host = filter.clone();
                if host.zone == Some(Zone::Battlefield) {
                    host.zone = None;
                }
                return format!(
                    "it was unattached from {}",
                    ensure_indefinite_article(&host.description())
                );
            }
            // "this creature has another activated ability" (Tazri's granted
            // mana ability): the source has one more activated ability than
            // the one being activated.
            if filter.min_activated_abilities == Some(2) {
                let mut rest = filter.clone();
                rest.min_activated_abilities = None;
                if rest.zone == Some(Zone::Battlefield) {
                    rest.zone = None;
                }
                let noun = match rest.card_types.as_slice() {
                    [card_type] => {
                        let mut only_type = ObjectFilter::default();
                        only_type.card_types = vec![*card_type];
                        (rest == only_type).then(|| describe_card_type_word_local(*card_type).to_string())
                    }
                    [] if rest == ObjectFilter::default() => Some("permanent".to_string()),
                    _ => None,
                };
                if let Some(noun) = noun {
                    return format!("this {noun} has another activated ability");
                }
            }
            if filter.modified {
                let mut state = filter.clone();
                state.modified = false;
                if state.zone == Some(Zone::Battlefield) { state.zone = None; }
                if state == ObjectFilter::default() {
                    return condition_clause(ConditionSubject::Source(ironsmith_core::filter_model::this_src().to_string()), ConditionVerb::Is, "modified");
                }
            }
            // "unless it's attacking or blocking" (Tromokratis): a bare
            // combat-role check of the source reads as its predicate.
            if filter.attacking != filter.blocking {
                let mut state = filter.clone();
                state.attacking = false;
                state.blocking = false;
                if state.zone == Some(Zone::Battlefield) {
                    state.zone = None;
                }
                if state == ObjectFilter::default() {
                    return if filter.blocking { "it's blocking" } else { "it's attacking" }
                        .to_string();
                }
            }
            let exact_zone_branch = |branch: &ObjectFilter, zone: Zone| {
                let mut expected = ObjectFilter::default();
                expected.zone = Some(zone);
                branch == &expected
            };
            if matches!(filter.any_of.as_slice(), [command, battlefield]
                if exact_zone_branch(command, Zone::Command)
                    && exact_zone_branch(battlefield, Zone::Battlefield))
            {
                return format!("{this_src} is in the command zone or on the battlefield", this_src = ironsmith_core::filter_model::this_src()).to_string();
            }
            let mut entered_this_turn = ObjectFilter::creature();
            entered_this_turn.entered_battlefield_this_turn = true;
            if *filter == entered_this_turn {
                return "this creature entered the battlefield this turn".to_string();
            }
            let mut was_dealt_damage = ObjectFilter::creature();
            was_dealt_damage.was_dealt_damage_this_turn = true;
            if *filter == was_dealt_damage {
                return condition_clause(ConditionSubject::Source("this creature".to_string()), ConditionVerb::Was, "dealt damage this turn");
            }
            let mut dealt_damage_to_opponent = ObjectFilter::creature();
            dealt_damage_to_opponent.dealt_damage_to_player_this_turn =
                Some(PlayerFilter::Opponent);
            if *filter == dealt_damage_to_opponent {
                return "this creature dealt damage to an opponent this turn".to_string();
            }
            if let Some(text) = describe_source_matches_keyword_condition(filter) {
                return text;
            }
            // "unless it has an even number of counters on it" (Sab-Sunen):
            // a parity of the source's own counters is what it has.
            if let Some(parity @ (ironsmith_core::filter_model::ParityRequirement::Odd
            | ironsmith_core::filter_model::ParityRequirement::Even)) = filter.total_counters_parity
                && {
                    let mut rest = filter.clone();
                    rest.total_counters_parity = None;
                    rest.zone = None;
                    rest.source = false;
                    rest.source_surface = None;
                    rest == ObjectFilter::default()
                }
            {
                let parity = if parity == ironsmith_core::filter_model::ParityRequirement::Odd { "odd" } else { "even" };
                return format!("it has an {parity} number of counters on it");
            }
            // "it has no oil counters on it".
            if let Some(absent) = &filter.without_counter
                && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    without_counter: None,
                    zone: None,
                    ..ironsmith_core::filter_model::ObjectFilterFields::from(filter.clone())
                })) == ObjectFilter::default()
            {
                return match absent {
                    ironsmith_core::CounterConstraint::Typed(counter_type) => format!(
                        "it has no {} counters on it",
                        counter_type.description()
                    ),
                    ironsmith_core::CounterConstraint::Any => {
                        "it has no counters on it".to_string()
                    }
                    _ => condition_clause(
                        ConditionSubject::Source(ironsmith_core::filter_model::this_perm().to_string()),
                        ConditionVerb::Is,
                        &ensure_indefinite_article(&filter.description()),
                    ),
                };
            }
            let desc = filter.description();
            let stripped = strip_leading_article(&desc).to_ascii_lowercase();
            if stripped == "permanent" {
                condition_clause(ConditionSubject::Source(ironsmith_core::filter_model::this_src().to_string()), ConditionVerb::Is, "a permanent")
            } else {
                condition_clause(ConditionSubject::Source(ironsmith_core::filter_model::this_perm().to_string()), ConditionVerb::Is, &ensure_indefinite_article(&desc))
            }
        }
        Condition::AttachedToSourceMatches(filter) => {
            let mut without_orientation = filter.clone();
            without_orientation.face_down = None;
            if let Some(face_down) = filter.face_down
                && without_orientation == ObjectFilter::default()
            {
                return format!(
                    "enchanted {} is face {}",
                    ironsmith_core::filter_model::enchanted_object_noun().as_deref().unwrap_or("permanent"),
                    if face_down { "down" } else { "up" }
                );
            }
            let mut enchanted_creature_power = ObjectFilter::creature();
            enchanted_creature_power.power =
                Some(crate::filter::Comparison::GreaterThanOrEqual(4));
            if *filter == enchanted_creature_power {
                return "enchanted creature's power is 4 or greater".to_string();
            }
            // "if enchanted permanent is a creature with the greatest power
            // among creatures on the battlefield" (Historian's Wisdom): the
            // attached object is a creature whose power equals the global
            // creature maximum.
            if let Some(crate::filter::Comparison::EqualExpr(value)) = &filter.power
                && let Value::GreatestPower(among) = value.as_ref()
            {
                let mut rest = filter.clone();
                rest.power = None;
                let global_creatures = ObjectFilter::creature().in_zone(Zone::Battlefield);
                if (rest == global_creatures || rest == ObjectFilter::creature())
                    && (*among == global_creatures || *among == ObjectFilter::creature())
                {
                    return "enchanted permanent is a creature with the greatest power among creatures on the battlefield"
                        .to_string();
                }
            }
            if filter.subtypes.contains(&Subtype::Equipment)
                && filter
                    .attached_to_object
                    .as_deref()
                    .is_some_and(|attached_to| *attached_to == ObjectFilter::creature())
            {
                return "enchanted Equipment is attached to a creature".to_string();
            }
            // "if enchanted creature is red" (Ray of Frost), "if enchanted
            // creature has flying" (Earthbind), "if enchanted permanent is
            // tapped" (Volition Reins): one quality of the attached object
            // is a predicate of "enchanted <kind>".
            if ironsmith_core::semantic_audit::semantic_audit_active() {
                let mut kind = filter.clone();
                kind.zone = None;
                kind.union_surface = Default::default();
                let colors = kind.colors.take();
                let keywords = std::mem::take(&mut kind.static_abilities);
                let markers = std::mem::take(&mut kind.ability_markers);
                let tapped = std::mem::take(&mut kind.tapped);
                let color_names = colors.map_or_else(Vec::new, |colors| {
                    [
                        (crate::color::Color::White, "white"),
                        (crate::color::Color::Blue, "blue"),
                        (crate::color::Color::Black, "black"),
                        (crate::color::Color::Red, "red"),
                        (crate::color::Color::Green, "green"),
                    ]
                    .into_iter()
                    .filter(|(color, _)| colors.contains(*color))
                    .map(|(_, name)| name)
                    .collect()
                });
                let keyword = match (keywords.as_slice(), markers.as_slice()) {
                    ([keyword], []) => describe_source_condition_static_ability(*keyword).map(str::to_string),
                    ([], [marker]) => Some(marker.clone()),
                    _ => None,
                };
                let is_creature = {
                    let mut creature = ObjectFilter::default();
                    creature.card_types = vec![CardType::Creature];
                    kind == creature
                };
                let qualities = usize::from(colors.is_some())
                    + keywords.len()
                    + markers.len()
                    + usize::from(tapped);
                if qualities == 1 {
                    if is_creature && let [color] = color_names.as_slice() {
                        return format!("enchanted creature is {color}");
                    }
                    if is_creature && let Some(keyword) = keyword {
                        return format!("enchanted creature has {keyword}");
                    }
                    if tapped && kind == ObjectFilter::default() {
                        return "enchanted permanent is tapped".to_string();
                    }
                }
            }
            let desc = filter.description();
            format!(
                "the permanent {this_src} is attached to is {}",
                ensure_indefinite_article(&desc)
            , this_src = ironsmith_core::filter_model::this_src())
        }
        Condition::AttachmentCount {
            attachment,
            host: ironsmith_core::AttachmentConditionHost::Matching(host),
            comparison: ironsmith_core::Comparison::GreaterThanOrEqual(1),
            ..
        } if attachment.name.is_some() => format!(
            "{} is attached to {}",
            ensure_indefinite_article(&attachment.description()),
            ensure_indefinite_article(&host.description()),
        ),
        Condition::AttachmentCount {
            attachment,
            host,
            comparison,
            display,
        } => match ironsmith_core::semantic_audit::authored(Some(display)) {
            Some(display) => display.to_string(),
            None => {
                let host = match host {
                    ironsmith_core::AttachmentConditionHost::Source => ironsmith_core::filter_model::this_perm().to_string(),
                    ironsmith_core::AttachmentConditionHost::SourceAttachedObject => {
                        "the object this is attached to".to_string()
                    }
                    ironsmith_core::AttachmentConditionHost::Matching(filter) => {
                        ensure_indefinite_article(&filter.description())
                    }
                };
                format!(
                    "the number of {} attached to {host} {}",
                    pluralize_noun_phrase(attachment.describe().without_article()),
                    describe_comparison(comparison)
                )
            }
        },
        Condition::SourceHasNoCounter(counter_type) => {
            format!("there are no {} counters on it", counter_type.description())
        }
        Condition::SourceHasCounterAtLeast {
            counter_type,
            count,
            surface,
        } => match surface {
            crate::effect::SourceCounterThresholdSurface::ThereAreOn(source) => {
                let count_text = small_number_word(*count).unwrap_or_else(|| count.to_string());
                format!(
                    "there are {count_text} or more {} counters on {}",
                    counter_type.description(),
                    source.display_text()
                )
            }
            crate::effect::SourceCounterThresholdSurface::SourceHas => {
                if *count == 1 {
                    condition_clause(
                        ConditionSubject::Source(ironsmith_core::filter_model::this_src().to_string()),
                        ConditionVerb::Has,
                        &format!(
                            "{} on it",
                            with_indefinite_article(&format!(
                                "{} counter",
                                counter_type.description()
                            ))
                        ),
                    )
                } else {
                    // Oracle text spells small thresholds ("five or more").
                    let count_text =
                        small_number_word(*count).unwrap_or_else(|| count.to_string());
                    condition_clause(
                        ConditionSubject::Source(ironsmith_core::filter_model::this_src().to_string()),
                        ConditionVerb::Has,
                        &format!(
                            "{count_text} or more {} counters on it",
                            counter_type.description()
                        ),
                    )
                }
            }
            crate::effect::SourceCounterThresholdSurface::SourceHasOneOrMore => condition_clause(
                ConditionSubject::Source(ironsmith_core::filter_model::this_src().to_string()),
                ConditionVerb::Has,
                &format!("one or more {} counters on it", counter_type.description()),
            ),
        },
        Condition::SourceHasCountersAtLeast(1) => condition_clause(ConditionSubject::Source(ironsmith_core::filter_model::this_src().to_string()), ConditionVerb::Has, "counters on it"),
        Condition::SourceHasCountersAtLeast(count) => {
            let count_text = small_number_word(*count).unwrap_or_else(|| count.to_string());
            format!("there are {count_text} or more counters on it")
        }
        Condition::SourcePowerAtLeast(min_power, surface) => match surface {
            ironsmith_core::SourcePowerThresholdSurface::Has => {
                format!("this has power {min_power} or greater")
            }
            ironsmith_core::SourcePowerThresholdSurface::Possessive => format!(
                "{}'s power is {min_power} or greater",
                ironsmith_core::filter_model::source_self_reference("this creature")
            ),
            ironsmith_core::SourcePowerThresholdSurface::PossessiveOrMore => format!(
                "{}'s power is {min_power} or more",
                ironsmith_core::filter_model::source_self_reference("this creature")
            ),
        },
        Condition::TargetIsAttacking => "the target is attacking".to_string(),
        Condition::ManaSpentToCastThisSpellAtLeast { amount, symbol } => {
            let amount_text = small_number_word(*amount).unwrap_or_else(|| amount.to_string());
            if let Some(symbol) = symbol {
                if *amount == 1 {
                    format!("{} was spent to cast this spell", describe_mana_symbol(*symbol))
                } else if *amount == 2 {
                    // The hybrid-evoke cycle prints "if {W}{W} was spent".
                    format!(
                        "{}{} was spent to cast this spell",
                        describe_mana_symbol(*symbol),
                        describe_mana_symbol(*symbol)
                    )
                } else {
                    // Adamant-style oracle keeps "at least three white mana".
                    let color = match symbol {
                        crate::mana::ManaSymbol::White => "white".to_string(),
                        crate::mana::ManaSymbol::Blue => "blue".to_string(),
                        crate::mana::ManaSymbol::Black => "black".to_string(),
                        crate::mana::ManaSymbol::Red => "red".to_string(),
                        crate::mana::ManaSymbol::Green => "green".to_string(),
                        other => describe_mana_symbol(*other),
                    };
                    format!("at least {amount_text} {color} mana was spent to cast this spell")
                }
            } else {
                format!("at least {amount_text} mana was spent to cast this spell")
            }
        }
        Condition::SnowManaOfAnySpellColorSpentToCastThisSpell
        | Condition::TriggeringSpellSnowManaOfAnySpellColorSpentToCast => {
            "{S} of any of that spell's colors was spent to cast it".to_string()
        }
        Condition::SameColorManaSpentToCastThisSpellAtLeast(amount) => {
            let amount_text = small_number_word(*amount)
                .unwrap_or_else(|| amount.to_string());
            format!("at least {amount_text} mana of the same color was spent to cast it")
        }
        Condition::ColorsOfManaSpentToCastThisSpellOrMore(amount) => {
            let amount_text = small_number_word(*amount)
                .unwrap_or_else(|| amount.to_string());
            format!("{} or more colors of mana were spent to cast it", amount_text)
        }
        // Rendered as its gate; the trigger-only timing is the surrounding
        // ability's presentation, not part of the condition's words.
        Condition::TriggerEventOnly(inner) => describe_condition(inner),
        Condition::ColorsOfManaSpentToActivateThisAbility { amount, exactly } => {
            let amount_text = small_number_word(*amount)
                .unwrap_or_else(|| amount.to_string());
            if *exactly {
                format!("exactly {amount_text} colors of mana were spent to activate this ability")
            } else {
                format!("{amount_text} or more colors of mana were spent to activate this ability")
            }
        }
        Condition::YouControlCommander => "you control a commander".to_string(),
        Condition::TargetObjectsHaveDifferentColorSets => {
            "either target object is a color the other isn't".to_string()
        }
        Condition::TargetMatches(filter) => {
            if filter.ability_markers.len() == 1 {
                let mut remainder = filter.clone();
                let ability = remainder.ability_markers.remove(0);
                if remainder == ObjectFilter::default() {
                    return format!("it has {ability}");
                }
            }
            if filter.modified {
                let mut remainder = filter.clone();
                remainder.modified = false;
                if remainder == ObjectFilter::default() {
                    return "it's modified".to_string();
                }
            }
            // Bare combat-role checks read as predicates of the object:
            // "as long as it isn't attacking or blocking".
            {
                let mut remainder = filter.clone();
                remainder.attacking = false;
                remainder.blocking = false;
                remainder.nonattacking = false;
                remainder.nonblocking = false;
                // Combat roles exist only on the battlefield; an explicit
                // battlefield zone ("or blocking" read as a permanent) adds
                // nothing to the predicate (Tromokratis).
                if remainder.zone == Some(Zone::Battlefield) {
                    remainder.zone = None;
                }
                if remainder == ObjectFilter::default() {
                    let rendered = match (
                        filter.attacking,
                        filter.blocking,
                        filter.nonattacking,
                        filter.nonblocking,
                    ) {
                        (true, true, false, false) => Some("it's attacking or blocking"),
                        (true, false, false, false) => Some("it's attacking"),
                        (false, true, false, false) => Some("it's blocking"),
                        (false, false, true, true) => Some("it isn't attacking or blocking"),
                        (false, false, true, false) => Some("it isn't attacking"),
                        (false, false, false, true) => Some("it isn't blocking"),
                        _ => None,
                    };
                    if let Some(rendered) = rendered {
                        return rendered.to_string();
                    }
                }
            }
            let desc = filter.description();
            let stripped = strip_leading_article(&desc).to_ascii_lowercase();
            if stripped == "land" {
                "it's a land card".to_string()
            } else if stripped == "creature" {
                "it's a creature".to_string()
            } else if ironsmith_core::semantic_audit::semantic_audit_active() {
                // The tested object is the affected or targeted object, whichever
                // the ability names: "as long as it's a Human" (Bonds of Faith).
                format!("it's {}", ensure_indefinite_article(&desc))
            } else {
                format!("the target is {}", ensure_indefinite_article(&desc))
            }
        }
        Condition::TargetIsSoulbondPaired => {
            "the target is paired with another creature".to_string()
        }
        Condition::TaggedObjectMatches(tag, filter) => {
            // "if at least one creature card was exiled this way" (Kaya,
            // Orzhov Usurper): any-of match over the set an earlier
            // instruction acted on, with its authored quantifier.
            if filter.union_is_one_or_more()
                && let Some(action) = filter.prior_effect_action_surface()
                && filter.tagged_constraints.is_empty()
            {
                let mut noun = filter.clone();
                noun.zone = None;
                noun.set_prior_effect_action_surface(None);
                noun.set_union_one_or_more(false);
                let description = noun.description();
                let description = strip_leading_article(&description).trim().to_string();
                if !description.is_empty() {
                    return format!(
                        "at least one {description} was {} this way",
                        describe_prior_effect_action_clause(action)
                    );
                }
            }
            // "If the card's mana value is 4 or greater" (Demonlord
            // Belzenlok): a bare mana-value test on the moved card names no
            // card type.
            if tag.kind().is_result_of(crate::tag::TagRole::Moved)
                && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    mana_value: None,
                    zone: None,
                    union_surface: Default::default(),
                    ..ironsmith_core::filter_model::ObjectFilterFields::from(filter.clone())
                })) == ObjectFilter::default()
                && let Some(mana_value) = filter.mana_value.as_ref()
            {
                return format!(
                    "the card's mana value is {}",
                    describe_filter_comparison_tail(mana_value)
                );
            }
            // "if it has a single target" (Grip of Chaos, Captured by the
            // Consulate): only the triggering stack object's target count.
            if tag.as_str() == "triggering"
                && filter
                    .target_count
                    .as_ref()
                    .is_some_and(|count| count.min == 1 && count.max == Some(1))
                && {
                    let mut bare = filter.clone();
                    bare.target_count = None;
                    bare == ObjectFilter::default()
                }
            {
                return condition_clause(ConditionSubject::It, ConditionVerb::Has, "a single target");
            }
            // "if its power is greater than this creature's power" (Ensign
            // Harry Kim, Pelt Collector; Hulkling for toughness): the
            // triggering object's power or toughness against this source's,
            // with nothing else asked of it.
            if tag.as_str() == "triggering" {
                let greater_than_source = |comparison: &Option<crate::filter::Comparison>, source: Value| {
                    matches!(
                        comparison,
                        Some(crate::filter::Comparison::GreaterThanExpr(value))
                            if value.unhinted() == &source
                    )
                };
                let mut bare = filter.clone();
                bare.power = None;
                bare.toughness = None;
                bare.zone = None;
                if bare == ObjectFilter::default() {
                    if greater_than_source(&filter.power, Value::SourcePower) && filter.toughness.is_none() {
                        return "its power is greater than this creature's power".to_string();
                    }
                    if greater_than_source(&filter.toughness, Value::SourceToughness) && filter.power.is_none() {
                        return "its toughness is greater than this creature's toughness".to_string();
                    }
                }
            }
            // "return that card ... if it's a Samurai card" (Oathkeeper): a
            // card predicate read on the card the dies event put into the
            // graveyard.
            if tag.as_str() == "triggering"
                && filter.zone == Some(crate::zone::Zone::Graveyard)
                && filter.union_surface.explicit_card_noun()
            {
                let mut card = filter.clone();
                card.zone = None;
                return condition_clause(
                    ConditionSubject::It,
                    ConditionVerb::Is,
                    &ensure_indefinite_article(&card.description()),
                );
            }
            // "if that spell targets only this creature" (Ink-Treader
            // Nephilim), "if it targets ... other permanents you control"
            // (Orvar): an intervening-if about the cast spell's targets.
            if tag.as_str() == "triggering"
                && (filter.targets_object.is_some()
                    || filter.targets_player.is_some()
                    || filter.targets_only_object.is_some()
                    || filter.targets_only_player.is_some())
                && let Some(rest) = filter.describe().without_article()
                    .strip_prefix("spell that ")
                    .map(str::to_string)
            {
                return format!("that spell {rest}");
            }
            // "If the discarded card was multicolored" (Stormscale Anarch):
            // the card paid by a discard cost.
            if (tag.as_str() == "discarded_cost" || tag.kind().is_result_of(crate::tag::TagRole::DiscardCost))
                && filter.tagged_constraints.is_empty()
            {
                let mut card = filter.clone();
                card.zone = None;
                let description = card.description();
                let bare = strip_leading_article(&description).trim().to_string();
                let quality = bare.strip_suffix(" permanent").map(str::to_string);
                return match quality {
                    Some(adjective) if !adjective.contains(' ') => {
                        format!("the discarded card was {adjective}")
                    }
                    _ => format!(
                        "the discarded card was {}",
                        ensure_indefinite_article(&bare)
                    ),
                };
            }
            // "If the token is an Aura, untap Yenna" (Yenna, Redtooth
            // Regent): a subtype check on the token the ability just created.
            if tag.kind().is_result_of(crate::tag::TagRole::Created)
                && let [subtype] = filter.subtypes.as_slice()
                && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    subtypes: Vec::new(),
                    zone: None,
                    union_surface: Default::default(),
                    ..ironsmith_core::filter_model::ObjectFilterFields::from(filter.clone())
                })) == ObjectFilter::default()
            {
                return format!(
                    "the token is {}",
                    with_indefinite_article(&subtype.to_string())
                );
            }
            // "You may cast it without paying its mana cost if it's a spell
            // with lesser mana value" (Rashmi, Eternities Crafter): the
            // revealed card is a nonland card with mana value less than the
            // triggering spell's.
            if crate::cards::is_sentence_helper_tag(tag.as_str(), "revealed")
                && filter.excluded_card_types.as_slice() == [CardType::Land]
                && matches!(
                    filter.tagged_constraints.as_slice(),
                    [constraint] if constraint.tag.as_str() == "__it__"
                        && constraint.relation
                            == crate::filter::TaggedOpbjectRelation::ManaValueLtTagged
                )
                && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    excluded_card_types: Vec::new(),
                    tagged_constraints: Vec::new(),
                    zone: None,
                    union_surface: Default::default(),
                    ..ironsmith_core::filter_model::ObjectFilterFields::from(filter.clone())
                })) == ObjectFilter::default()
            {
                return condition_clause(
                    ConditionSubject::It,
                    ConditionVerb::Is,
                    "a spell with lesser mana value",
                );
            }
            if tag.as_str() == ironsmith_core::tag::SURVEIL_PUT_INTO_GRAVEYARD_TAG {
                let mut card = filter.clone();
                card.zone = None;
                card.tagged_constraints.clear();
                card.set_prior_effect_action_surface(None);
                return format!(
                    "you put {} into your graveyard this way",
                    ensure_indefinite_article(&card.description())
                );
            }
            if filter.zone == Some(Zone::Battlefield)
                && filter.prior_effect_action_surface()
                    == Some(crate::effect::PriorEffectAction::PutOntoBattlefield)
            {
                return condition_clause(
                    ConditionSubject::Named("that card".to_string()),
                    ConditionVerb::Was,
                    "put onto the battlefield this way",
                );
            }
            // "if that creature entered this turn" (Samut, Vizier of
            // Naktamun): a bare entered-this-turn check on the referenced
            // object.
            if filter.entered_battlefield_this_turn
                && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    entered_battlefield_this_turn: false,
                    zone: None,
                    union_surface: Default::default(),
                    ..ironsmith_core::filter_model::ObjectFilterFields::from(filter.clone())
                })) == ObjectFilter::default()
            {
                use ironsmith_core::DemonstrativeAntecedentSurface as Surface;
                let subject = match filter.demonstrative_antecedent_surface() {
                    Some(Surface::Creature) => "that creature",
                    Some(Surface::Permanent) => "that permanent",
                    Some(Surface::Artifact) => "that artifact",
                    Some(Surface::Land) => "that land",
                    _ => "it",
                };
                return format!("{subject} entered this turn");
            }
            // "If it's renowned, untap it." (Enshrouding Mist): a bare
            // permanent status reads as a predicate adjective.
            if (filter.renowned || filter.modified)
                && !(filter.renowned && filter.modified)
                && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    renowned: false,
                    modified: false,
                    zone: None,
                    union_surface: Default::default(),
                    ..ironsmith_core::filter_model::ObjectFilterFields::from(filter.clone())
                })) == ObjectFilter::default()
                && matches!(filter.zone, None | Some(Zone::Battlefield))
            {
                return condition_clause(
                    ConditionSubject::It,
                    ConditionVerb::Is,
                    if filter.renowned { "renowned" } else { "modified" },
                );
            }
            // "if it has the least power or is tied for least power among
            // creatures on the battlefield" (Wretched Banquet).
            if let Some(crate::filter::Comparison::EqualExpr(bound)) = &filter.power
                && let Value::LeastPower(among) = bound.as_ref()
                && *among == ObjectFilter::creature().in_zone(Zone::Battlefield)
                && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    power: None,
                    union_surface: Default::default(),
                    ..ironsmith_core::filter_model::ObjectFilterFields::from(filter.clone())
                })) == ObjectFilter::default()
            {
                return "it has the least power or is tied for least power among creatures on the battlefield".into();
            }
            // "if another permanent with the same name is on the battlefield"
            // (Winnow): a pre-action name check against the battlefield.
            if let [relation] = filter.characteristic_relations.as_slice()
                && relation.kind == ironsmith_core::ObjectCharacteristicRelationKind::SharesAny
                && relation.characteristics.as_slice() == [ironsmith_core::ObjectCharacteristic::Name]
                && relation.comparison.zone == Some(Zone::Battlefield)
                && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    characteristic_relations: Vec::new(),
                    union_surface: Default::default(),
                    zone: None,
                    ..ironsmith_core::filter_model::ObjectFilterFields::from(filter.clone())
                })) == ObjectFilter::default()
            {
                return "another permanent with the same name is on the battlefield".to_string();
            }
            // "If it's a creature card" (Deadbridge Chant, Cellar Door): a
            // nontoken type check on a card reads with the card noun.
            if filter.nontoken
                && filter.card_types.len() == 1
                && filter.zone.is_none()
                && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    card_types: Vec::new(),
                    nontoken: false,
                    use_face_up_characteristics: false,
                    union_surface: Default::default(),
                    ..ironsmith_core::filter_model::ObjectFilterFields::from(filter.clone())
                })) == ObjectFilter::default()
            {
                return condition_clause(
                    ConditionSubject::It,
                    ConditionVerb::Is,
                    &with_indefinite_article(&format!(
                        "{} card",
                        filter.card_types[0].name()
                    )),
                );
            }
            if filter.was_blocked_this_turn {
                let mut plain = filter.clone();
                plain.was_blocked_this_turn = false;
                if plain.zone == Some(Zone::Battlefield) { plain.zone = None; }
                plain.set_demonstrative_antecedent_surface(None);
                if plain == ObjectFilter::default() { return condition_clause(ConditionSubject::It, ConditionVerb::Was, "blocked this turn"); }
            }

            if let [constraint] = filter.tagged_constraints.as_slice()
                && constraint.tag.as_str() == "__chosen_name__"
                && constraint.relation == crate::filter::TaggedOpbjectRelation::SameNameAsTagged
            {
                let mut remainder = filter.clone();
                remainder.tagged_constraints.clear();
                if remainder == ObjectFilter::default() {
                    return condition_clause(
                        ConditionSubject::Named("that card".to_string()),
                        ConditionVerb::Has,
                        "the chosen name",
                    );
                }
            }
            // "if it's equipped" / "if it's enchanted": the triggering
            // object has any Equipment (or Aura) attached.
            if tag.as_str() == "triggering"
                && let Some(attached) = filter.with_attached_object.as_deref()
            {
                let adjective = match attached.subtypes.as_slice() {
                    [crate::types::Subtype::Equipment] => Some("equipped"),
                    [crate::types::Subtype::Aura] => Some("enchanted"),
                    _ => None,
                };
                let mut bare_attached = attached.clone();
                bare_attached.subtypes.clear();
                bare_attached.card_types.clear();
                bare_attached.zone = None;
                let mut rest = filter.clone();
                rest.with_attached_object = None;
                if rest.zone == Some(Zone::Battlefield) {
                    rest.zone = None;
                }
                if let Some(adjective) = adjective
                    && bare_attached == ObjectFilter::default()
                    && rest == ObjectFilter::default()
                {
                    return condition_clause(ConditionSubject::It, ConditionVerb::Is, adjective);
                }
            }
            if filter.attacked_this_turn {
                let mut plain = filter.clone();
                plain.attacked_this_turn = false;
                if plain.zone == Some(Zone::Battlefield) {
                    plain.zone = None;
                }
                if plain == ObjectFilter::default() {
                    return "it attacked this turn".into();
                }
            }
            if let [attacked, blocked] = filter.any_of.as_slice() {
                let attacked_only = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    attacked_this_turn: true,
                    ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::default())
                });
                let blocked_only = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    blocked_this_turn: true,
                    ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::default())
                });
                let mut rest = filter.clone();
                rest.any_of.clear();
                if rest.zone == Some(Zone::Battlefield) {
                    rest.zone = None;
                }
                if attacked == &attacked_only
                    && blocked == &blocked_only
                    && rest == ObjectFilter::default()
                {
                    return "it attacked or blocked this turn".into();
                }
            }
            if filter.attacking_player_only
                && filter.attacking_player_or_planeswalker_controlled_by == Some(PlayerFilter::Opponent)
            {
                let mut plain = filter.clone();
                plain.attacking_player_only = false;
                plain.attacking_player_or_planeswalker_controlled_by = None;
                plain.attacking = false;
                if plain.zone == Some(Zone::Battlefield) { plain.zone = None; }
                if plain == ObjectFilter::default() {
                    return condition_clause(
                        ConditionSubject::It,
                        ConditionVerb::Is,
                        "attacking one of your opponents",
                    );
                }
            }
            if filter.zone == Some(Zone::Exile) && filter.has_plural_pronoun_reference_surface() {
                let mut plain = filter.clone();
                plain.zone = None;
                plain.set_plural_pronoun_reference_surface(false);
                plain.union_surface = plain.union_surface.with_one_or_more(false);
                if plain == ObjectFilter::default() {
                    return if filter.union_surface.one_or_more() { "any of those cards remain exiled" } else { "those cards remain exiled" }.to_string();
                }
            }
            if let Some(zone) = filter.zone.filter(|zone| *zone != Zone::Battlefield) {
                let mut remainder = filter.clone();
                remainder.zone = None;
                if remainder == ObjectFilter::default() {
                    return match zone {
                        Zone::Exile => {
                            condition_clause(ConditionSubject::It, ConditionVerb::Is, "exiled")
                        }
                        Zone::Battlefield => condition_clause(
                            ConditionSubject::Named("this object".to_string()),
                            ConditionVerb::Is,
                            "on the battlefield",
                        ),
                        _ => condition_clause(
                            ConditionSubject::It,
                            ConditionVerb::Is,
                            &format!("in {}", zone.name()),
                        ),
                    };
                }
            }
            if matches!(tag.as_str(), "equipped" | "enchanted")
                && let Some(states) = exact_attachment_state_reference(tag, filter)
            {
                return condition_clause(
                    ConditionSubject::It,
                    ConditionVerb::Is,
                    &states.join(" or "),
                );
            }
            if filter.zone == Some(Zone::Hand)
                && filter.prior_effect_action_surface()
                    == Some(crate::effect::PriorEffectAction::Returned)
                && filter.demonstrative_antecedent_surface()
                    == Some(ironsmith_core::DemonstrativeAntecedentSurface::Card)
            {
                return condition_clause(
                    ConditionSubject::Named("that card".to_string()),
                    ConditionVerb::Is,
                    "returned to its owner's hand this way",
                );
            }
            if filter.ability_markers.len() == 1
            {
                let mut remainder = filter.clone();
                let ability = remainder.ability_markers.remove(0);
                remainder.set_trailing_candidate_ability_condition_surface(false);
                if remainder == ObjectFilter::default() {
                    return condition_clause(
                        ConditionSubject::It,
                        ConditionVerb::Has,
                        &ability.to_string(),
                    );
                }
            }
            // Revealed/exiled card predicates can retain the generic
            // battlefield zone supplied by constructors such as
            // `ObjectFilter::creature()`. The observation tag proves this is
            // a card reference, so clear only that presentation scaffolding.
            let display_filter = if tagged_condition_is_known_card_reference(tag)
                && filter.zone == Some(Zone::Battlefield)
            {
                let mut display = filter.clone();
                display.zone = None;
                Some(display)
            } else {
                None
            };
            let filter = display_filter.as_ref().unwrap_or(filter);
            // A bare color set is an adjective predicate in oracle ("If that
            // permanent is green"), not a classified noun ("it is a green
            // permanent") — the same rule the last-known-information arm
            // below applies to its past-tense form. An attachment tag names
            // its own subject ("equipped creature is green") through the
            // dedicated attached-object describer further down.
            // A bare supertype is likewise an adjective ("If that creature is
            // legendary"), never "a legendary permanent".
            if !matches!(tag.as_str(), "equipped" | "enchanted") && !filter.supertypes.is_empty() {
                let mut remainder = filter.clone();
                remainder.supertypes.clear();
                remainder.set_demonstrative_antecedent_surface(None);
                if remainder.zone == Some(Zone::Battlefield) {
                    remainder.zone = None;
                }
                if remainder == ObjectFilter::default() {
                    let adjectives = filter
                        .supertypes
                        .iter()
                        .map(|supertype| supertype.to_string().to_ascii_lowercase())
                        .collect::<Vec<_>>()
                        .join(" ");
                    let subject = match filter.demonstrative_antecedent_surface() {
                        Some(surface) => ConditionSubject::Named(surface.phrase().to_string()),
                        None => ConditionSubject::It,
                    };
                    return condition_clause(subject, ConditionVerb::Is, &adjectives);
                }
            }
            // "if a black card was milled this way" (Grist, the Plague
            // Swarm): a hidden-zone action's result set is checked for any
            // matching card.
            if let Some(action @ ("milled" | "discarded" | "revealed")) =
                this_way_action_from_tag(tag)
                && let Some(colors) = bare_color_adjective_words(filter)
            {
                return condition_clause(
                    ConditionSubject::Named(format!("{} card", with_indefinite_article(&colors))),
                    ConditionVerb::Was,
                    &format!("{action} this way"),
                );
            }
            if !matches!(tag.as_str(), "equipped" | "enchanted")
                && let Some(colors) = bare_color_adjective_words(filter)
            {
                let subject = match filter.demonstrative_antecedent_surface() {
                    Some(surface) => ConditionSubject::Named(surface.phrase().to_string()),
                    None => ConditionSubject::It,
                };
                return condition_clause(subject, ConditionVerb::Is, &colors);
            }
            let mut same_name_comparison_set = filter.clone();
            let before = same_name_comparison_set.tagged_constraints.len();
            same_name_comparison_set
                .tagged_constraints
                .retain(|constraint| {
                    !(constraint.tag.as_str() == "__it__"
                        && constraint.relation
                            == crate::filter::TaggedOpbjectRelation::SameNameAsTagged)
                });
            if same_name_comparison_set.tagged_constraints.len() != before {
                let comparison = ensure_indefinite_article(&same_name_comparison_set.description());
                return condition_clause(
                    ConditionSubject::It,
                    ConditionVerb::Has,
                    &format!("the same name as {comparison}"),
                );
            }
            if let Some(surface) = filter.demonstrative_antecedent_surface() {
                let mut quality = filter.clone();
                quality.set_demonstrative_antecedent_surface(None);
                if let Some(property) =
                    describe_demonstrative_object_property(surface.phrase(), &quality, false)
                {
                    return property;
                }
                if quality.ability_markers.len() == 1 {
                    let ability = quality.ability_markers.remove(0);
                    let mut expected = ObjectFilter::default();
                    if surface
                        == ironsmith_core::DemonstrativeAntecedentSurface::Creature
                    {
                        expected.card_types.push(CardType::Creature);
                    }
                    if quality == expected {
                        return condition_clause(
                            ConditionSubject::Named(surface.phrase().to_string()),
                            ConditionVerb::Has,
                            &ability.to_string(),
                        );
                    }
                }
                let description = ensure_indefinite_article(&quality.description());
                return condition_clause(
                    ConditionSubject::Named(surface.phrase().to_string()),
                    ConditionVerb::Is,
                    &description,
                );
            }
            if tagged_condition_is_known_card_reference(tag)
                && simple_type_identity_condition_filter(filter)
                && (!filter.card_types.is_empty() || !filter.all_card_types.is_empty())
            {
                let mut identity = filter.clone();
                // Printed-card identity excludes tokens implicitly; the card
                // noun below already conveys that constraint.
                if identity.use_face_up_characteristics {
                    identity.nontoken = false;
                }
                let description = ensure_indefinite_article(&identity.description());
                let card_description = format!("{description} card");
                return condition_clause(
                    ConditionSubject::It,
                    ConditionVerb::Is,
                    &card_description,
                );
            }
            if let Some(surface) = filter.shared_type_antecedent_surface()
                && let [constraint] = filter.tagged_constraints.as_slice()
                && constraint.relation == crate::filter::TaggedOpbjectRelation::SharesCardType
                && constraint.tag.as_str() == "triggering"
            {
                let mut remaining = filter.clone(); remaining.tagged_constraints.clear();
                if remaining == ObjectFilter::default() { return format!("it shares a card type with {}", surface.phrase()); }
            }
            if crate::cards::is_sentence_helper_tag(tag.as_str(), "revealed") {
                let mut remainder = filter.clone();
                let shared_with_triggering = remainder
                    .tagged_constraints
                    .iter()
                    .filter(|constraint| {
                        constraint.tag.as_str() == "triggering"
                            && constraint.relation
                                == crate::filter::TaggedOpbjectRelation::SharesCardType
                    })
                    .count();
                remainder.tagged_constraints.retain(|constraint| {
                    !(constraint.tag.as_str() == "triggering"
                        && constraint.relation
                            == crate::filter::TaggedOpbjectRelation::SharesCardType)
                });
                if shared_with_triggering == 1 && remainder == ObjectFilter::default() {
                    return "any of those cards shares a card type with that spell".to_string();
                }
            }
            // "Exile target creature that's attacking you if it's controlled
            // by the chosen player" (Stalking Leonin): a bare controller check
            // on the referenced object reads as a control clause. A stack
            // object's targeting predicate joins it as a second "if" clause
            // ("if it's controlled by the chosen player and if it targets you
            // or a permanent you control", Emissary of Grudges).
            if this_way_action_from_tag(tag).is_none()
                && !tagged_condition_is_known_card_reference(tag)
                && let Some(controller) = &filter.controller
            {
                let mut rest = filter.clone();
                rest.controller = None;
                if rest.zone == Some(Zone::Battlefield) {
                    rest.zone = None;
                }
                rest.union_surface = Default::default();
                let controlled = format!("it's controlled by {}", describe_player_filter(controller));
                if rest == ObjectFilter::default() {
                    return condition_clause(
                        ConditionSubject::It,
                        ConditionVerb::Is,
                        &format!("controlled by {}", describe_player_filter(controller)),
                    );
                }
                let targets_player = rest.targets_player.take();
                let targets_object = rest.targets_object.take();
                let any_of = std::mem::take(&mut rest.targets_any_of);
                if matches!(rest.zone, Some(Zone::Stack)) {
                    rest.zone = None;
                    rest.stack_kind = None;
                }
                if rest == ObjectFilter::default()
                    && (targets_player.is_some() || targets_object.is_some())
                {
                    let mut fragments = Vec::new();
                    if let Some(player) = &targets_player {
                        let text = describe_player_filter(player);
                        fragments.push(if text == "you" {
                            text
                        } else {
                            ensure_indefinite_article(&text)
                        });
                    }
                    if let Some(object) = &targets_object {
                        fragments.push(ensure_indefinite_article(&object.description()));
                    }
                    let joiner = if any_of { " or " } else { " and " };
                    return format!("{controlled} and if it targets {}", fragments.join(joiner));
                }
            }
            // "unless it's that card" (Curse of Unbinding's revealed
            // remainder): an identity match against one other tagged card,
            // not a type check.
            if let [constraint] = filter.tagged_constraints.as_slice()
                && constraint.relation == crate::filter::TaggedOpbjectRelation::SameStableId
                && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    tagged_constraints: Vec::new(),
                    ..ironsmith_core::filter_model::ObjectFilterFields::from(filter.clone())
                })) == ObjectFilter::default()
            {
                return condition_clause(ConditionSubject::It, ConditionVerb::Is, "that card");
            }
            // An untyped, zone-unrestricted predicate on the triggering
            // object ("if it shares a card type with the exiled card",
            // Cemetery Gatekeeper) constrains a land or spell of any kind;
            // it never classifies the object as a permanent.
            if tag.as_str() == "triggering" && filter.zone.is_none() {
                let object_desc = filter.description_with_default_noun("object");
                if object_desc != filter.description()
                    && let Some(predicate) = strip_leading_article(&object_desc)
                        .trim()
                        .strip_prefix("object that ")
                {
                    return format!("it {predicate}");
                }
            }
            // "If it's a creature, it gets +1/+1" (Griffin Canyon, Teyo): a
            // bare type check on a permanent reference matches tokens too, so
            // it never reads with the card noun unless Oracle wrote one.
            // "Put two +1/+1 counters on target artifact ... If it isn't a
            // creature" (Tawnos's Tinkering): the counter recipient is that
            // same permanent reference, not a "this way" result set.
            if !tagged_condition_is_known_card_reference(tag)
                && (this_way_action_from_tag(tag).is_none()
                    || tag.as_str().split('_').next() == Some("counters"))
                && filter.zone.is_none()
                && !filter.has_explicit_card_noun()
                && !filter.nontoken
                && !filter.use_face_up_characteristics
                && let [card_type] = filter.card_types.as_slice()
                && filter.all_card_types.is_empty()
                && simple_type_identity_condition_filter(filter)
            {
                return condition_clause(
                    ConditionSubject::It,
                    ConditionVerb::Is,
                    &with_indefinite_article(&describe_card_type_word_local(*card_type)),
                );
            }
            let desc = if tagged_condition_is_known_card_reference(tag) {
                let mut card_filter = filter.clone();
                card_filter.set_explicit_card_noun(true);
                card_filter.description()
            } else {
                filter.description()
            };
            if filter.shares_creature_type_with_source
                && filter.zone.is_none()
                && filter.controller.is_none()
                && filter.owner.is_none()
                && filter.tagged_constraints.is_empty()
            {
                return "it shares a creature type with this creature".to_string();
            }
            if crate::cards::is_sentence_helper_tag(tag.as_str(), "exiled")
                && filter.zone == Some(Zone::Exile)
            {
                return "any of those cards remain exiled".to_string();
            }
            if let Some(condition) = describe_attached_object_color_condition(tag, filter) {
                return condition;
            }
            if let Some(condition) = describe_attached_object_type_condition(tag, filter) {
                return condition;
            }
            if let Some(condition) = describe_source_attachment_target_condition(tag, filter) {
                return condition;
            }
            if let Some(condition) = describe_sacrifice_cost_object_condition(tag, filter) {
                return condition;
            }
            // "Counter target spell if it would destroy a land you control":
            // the stack object's prospective action, not a characteristic of
            // the stack object itself.
            if let Some(would) = filter.would_act_on.as_ref() {
                return format!("it would {}", would.description());
            }
            // "If the sacrificed creature's toughness was 4 or greater"
            // (Witch's Oven): a stat threshold on the cost-sacrificed object.
            if tag.kind().is_named(crate::tag::TagRole::SacrificeCost)
                && let [card_type] = filter.card_types.as_slice()
                && let Some(text) = {
                    let mut rest = filter.clone();
                    rest.card_types.clear();
                    rest.zone = None;
                    let stat = match (rest.power.take(), rest.toughness.take()) {
                        (Some(cmp), None) => Some(("power", cmp)),
                        (None, Some(cmp)) => Some(("toughness", cmp)),
                        _ => None,
                    };
                    stat.filter(|_| {
                        rest.power_reference = Default::default();
                        rest.toughness_reference = Default::default();
                        rest == ObjectFilter::default()
                    })
                    .and_then(|(stat, cmp)| {
                        let bound = match cmp {
                            ironsmith_core::FilterComparison::GreaterThanOrEqual(n) => {
                                format!("{n} or greater")
                            }
                            ironsmith_core::FilterComparison::LessThanOrEqual(n) => {
                                format!("{n} or less")
                            }
                            ironsmith_core::FilterComparison::Equal(n) => n.to_string(),
                            _ => return None,
                        };
                        Some(format!(
                            "the sacrificed {}'s {stat} was {bound}",
                            describe_card_type_word_local(*card_type)
                        ))
                    })
                }
            {
                return text;
            }
            // "Destroy target artifact. If its mana value was 2 or less, ..."
            // (Seedship Impact, Fading Hope): a pure mana-value threshold on
            // the single object the prior action handled reads as a
            // possessive stat clause, not "a permanent with mana value N or
            // less was destroyed this way".
            // "Counter target spell. If that spell's mana value was 3 or
            // less, proliferate." (Reject Imperfection): a countered spell is
            // named as the spell.
            let possessive = if this_way_action_from_tag(tag) == Some("countered") {
                "that spell's"
            } else {
                "its"
            };
            if this_way_action_from_tag(tag).is_some_and(|action| {
                matches!(action, "destroyed" | "exiled" | "returned" | "countered")
            })
                && let Some(text) = {
                    let mut rest = filter.clone();
                    let cmp = rest.mana_value.take();
                    rest.zone = None;
                    rest.power_reference = Default::default();
                    rest.toughness_reference = Default::default();
                    cmp.filter(|_| rest == ObjectFilter::default())
                        .and_then(|cmp| match cmp {
                            ironsmith_core::FilterComparison::GreaterThanOrEqual(n) => {
                                Some(format!("{n} or greater"))
                            }
                            ironsmith_core::FilterComparison::LessThanOrEqual(n) => {
                                Some(format!("{n} or less"))
                            }
                            ironsmith_core::FilterComparison::Equal(n) => Some(n.to_string()),
                            _ => None,
                        })
                        .map(|bound| format!("{possessive} mana value was {bound}"))
                }
            {
                return text;
            }
            // A battlefield permanent cannot itself be countered. This
            // condition tests the source of the countered ability.
            if this_way_action_from_tag(tag) == Some("countered")
                && filter == &ObjectFilter::permanent()
            {
                return "a permanent's ability is countered this way".to_string();
            }
            // "If that spell targets a commander you control, instead ..."
            // (Bane's Contingency): a targeting test on the countered spell
            // itself, not on a permanent that was countered.
            if this_way_action_from_tag(tag) == Some("countered")
                && let Some(targeted) = filter.targets_object.as_deref()
                && {
                    let mut rest = filter.clone();
                    rest.targets_object = None;
                    rest.stack_kind = None;
                    rest.zone = None;
                    rest == ObjectFilter::default()
                }
            {
                return format!(
                    "that spell targets {}",
                    with_indefinite_article(&targeted.description())
                );
            }
            if let Some(action) = this_way_action_from_tag(tag) {
                let object = describe_player_tagged_object_text(tag, filter);
                if action == "put" && filter.zone == Some(Zone::Battlefield) {
                    return condition_clause(
                        ConditionSubject::Named(object),
                        ConditionVerb::Is,
                        "put onto the battlefield this way",
                    );
                }
                if action == "put" {
                    return describe_implicit_tagged_object_fallback_condition("it", &desc);
                }
                return if action == "died" {
                    format!("{object} died this way")
                } else if tag.kind().is_named(crate::tag::TagRole::Damaged) {
                    // Oracle states damage results in the present: "If a
                    // Werewolf is dealt damage this way".
                    condition_clause(
                        ConditionSubject::Named(object),
                        ConditionVerb::Is,
                        &format!("{action} this way"),
                    )
                } else {
                    condition_clause(
                        ConditionSubject::Named(object),
                        ConditionVerb::Was,
                        &format!("{action} this way"),
                    )
                };
            }
            // A condition over the declared choice set ("Choose target creature
            // you control and target creature an opponent controls. Put a
            // counter on the creature you control if it has power 4 or
            // greater") reads as a pronoun for the consequence's object.
            // "Whenever you cast a spell, if it's at least one of the chosen
            // colors" (Tablet of the Guilds): a bare chosen-color predicate
            // on the triggering spell.
            if tag.as_str() == "triggering" && filter.chosen_color && {
                let mut bare = filter.clone();
                bare.chosen_color = false;
                bare.zone = None;
                bare == ObjectFilter::default()
            } {
                return condition_clause(
                    ConditionSubject::It,
                    ConditionVerb::Is,
                    "at least one of the chosen colors",
                );
            }
            if is_implicit_reference_tag(tag.as_str()) || tag.as_str() == "__chosen_objects__" {
                // Keep implicit tags oracle-like: use pronouns rather than exposing tag keys.
                if tag.as_str() == "triggering" && is_aura_only_filter(filter) {
                    return condition_clause(
                        ConditionSubject::Named("that enchantment".to_string()),
                        ConditionVerb::Is,
                        "an Aura",
                    );
                }
                let subject_part = if matches!(tag.as_str(), "triggering" | "damaged") {
                    ConditionSubject::ThatObject
                } else {
                    ConditionSubject::It
                };
                let subject = subject_part.text();
                let card_context = is_generated_internal_tag(tag.as_str());
                // A type identity of the referenced object reads with the
                // pronoun, the trigger's own event object included ("If
                // it's a Spider", Aunt May; "if it's not a token").
                let is_clause = |noun_phrase: &str| {
                    condition_clause(
                        ConditionSubject::It,
                        ConditionVerb::Is,
                        &with_indefinite_article(noun_phrase),
                    )
                };

                if let Some(state_clause) =
                    describe_implicit_tagged_object_state_condition(subject, filter)
                {
                    return state_clause;
                }
                if tag.as_str() == "triggering"
                    && let Some(origin_clause) =
                        describe_triggering_graveyard_origin_condition(subject, filter)
                {
                    return origin_clause;
                }
                if let Some(any_of_clause) =
                    describe_implicit_tagged_object_any_of_condition(tag, filter)
                {
                    return any_of_clause;
                }
                if let Some(keyword_clause) = describe_exact_keyword_condition(subject, filter) {
                    return keyword_clause;
                }
                if let Some(quality_clause) =
                    describe_implicit_tagged_object_quality_condition(subject, filter)
                {
                    return quality_clause;
                }
                if let Some(pt_clause) =
                    describe_implicit_tagged_object_pt_condition(subject, filter)
                {
                    return pt_clause;
                }

                if !filter.all_card_types.is_empty()
                    && filter.card_types.is_empty()
                    && simple_type_identity_condition_filter(filter)
                {
                    let noun_phrase = if tagged_condition_is_known_card_reference(tag) {
                        format!("{desc} card")
                    } else {
                        desc.clone()
                    };
                    return is_clause(&noun_phrase);
                }

                if card_context
                    && !filter.card_types.is_empty()
                    && filter.zone.is_none()
                    && filter.controller.is_none()
                    && filter.owner.is_none()
                    && !filter.single_graveyard
                    && filter.targets_player.is_none()
                    && filter.targets_object.is_none()
                    && !filter.targets_any_of
                    && filter.all_card_types.is_empty()
                    && filter.excluded_card_types.is_empty()
                    && filter.subtypes.is_empty()
                    && !filter.type_or_subtype_union
                    && filter.excluded_subtypes.is_empty()
                    && filter.supertypes.is_empty()
                    && filter.excluded_supertypes.is_empty()
                    && filter.colors.is_none()
                    && filter.excluded_colors.is_empty()
                    && !filter.colorless
                    && !filter.multicolored
                    && !filter.monocolored
                    && filter.all_colors.is_none()
                    && filter.exactly_two_colors.is_none()
                    && !filter.historic
                    && !filter.nonhistoric
                    && !filter.token
                    && !filter.nontoken
                    && filter.face_down.is_none()
                    && !filter.other
                    && !filter.tapped
                    && !filter.untapped
                    && !filter.attacking
                    && !filter.nonattacking
                    && !filter.blocking
                    && !filter.nonblocking
                    && !filter.blocked
                    && !filter.unblocked
                    && !filter.entered_since_your_last_turn_ended
                    && filter.controlled_continuously_since_turn_began.is_none()
                    && filter.power.is_none()
                    && filter.toughness.is_none()
                    && filter.mana_value.is_none()
                    && filter.mana_value_eq_counters_on_source.is_none()
                    && !filter.has_mana_cost
                    && !filter.has_tap_activated_ability
                    && !filter.has_non_mana_activated_ability
                    && !filter.no_abilities
                    && !filter.no_x_in_cost
                    && !filter.has_x_in_cost
                    && filter.with_counter.is_none()
                    && filter.without_counter.is_none()
                    && filter.name.is_none()
                    && filter.excluded_name.is_none()
                    && filter.alternative_cast.is_none()
                    && filter.static_abilities.is_empty()
                    && filter.excluded_static_abilities.is_empty()
                    && filter.ability_markers.is_empty()
                    && filter.excluded_ability_markers.is_empty()
                    && !filter.is_commander
                    && !filter.noncommander
                    && filter.tagged_constraints.is_empty()
                    && filter.specific.is_none()
                    && filter.any_of.is_empty()
                    && !filter.source
                {
                    let words = filter
                        .card_types
                        .iter()
                        .map(|card_type| describe_card_type_word_local(*card_type).to_string())
                        .collect::<Vec<_>>();
                    let noun_phrase = format!("{} card", join_with_or(&words));
                    return is_clause(&noun_phrase);
                }

                let stripped = strip_leading_article(&desc).to_ascii_lowercase();
                // "if it's attached to a creature you control" (Stolen
                // Uniform): an attachment-only predicate has no head noun of
                // its own.
                if filter.attached_to_object.is_some() {
                    let mut rest = filter.clone();
                    rest.attached_to_object = None;
                    rest.union_surface = Default::default();
                    let phrase = filter.describe();
                    if rest == ObjectFilter::default()
                        && phrase.has_generic_head()
                        && let Some(attachment) = phrase.after_leading_head()
                    {
                        // The pronoun reads naturally for the trigger's own
                        // event object too ("if it's attached to ...").
                        return condition_clause(
                            ConditionSubject::It,
                            ConditionVerb::Is,
                            attachment.trim_start(),
                        );
                    }
                }
                if matches!(filter.controller, Some(PlayerFilter::Opponent))
                    && filter.card_types.len() == 1
                    && filter.card_types[0] == CardType::Creature
                    && filter.zone.is_none()
                    && filter.owner.is_none()
                    && filter.subtypes.is_empty()
                    && filter.excluded_card_types.is_empty()
                    && filter.excluded_subtypes.is_empty()
                    && filter.colors.is_none()
                    && filter.tagged_constraints.is_empty()
                    && filter.any_of.is_empty()
                    && !filter.source
                {
                    return "an opponent controls that creature".to_string();
                }
                if filter.power.is_some()
                    && filter.zone.is_none()
                    && filter.controller.is_none()
                    && filter.owner.is_none()
                    && !filter.single_graveyard
                    && filter.card_types.is_empty()
                    && filter.all_card_types.is_empty()
                    && filter.excluded_card_types.is_empty()
                    && filter.subtypes.is_empty()
                    && filter.excluded_subtypes.is_empty()
                    && filter.supertypes.is_empty()
                    && filter.excluded_supertypes.is_empty()
                    && filter.colors.is_none()
                    && filter.excluded_colors.is_empty()
                    && filter.toughness.is_none()
                    && filter.total_power_toughness.is_none()
                    && filter.mana_value.is_none()
                    && filter.name.is_none()
                    && filter.tagged_constraints.is_empty()
                    && filter.any_of.is_empty()
                    && !filter.source
                {
                    let comparison = match filter.power.as_ref().unwrap() {
                        ironsmith_core::FilterComparison::GreaterThan(n) => {
                            format!("is greater than {n}")
                        }
                        ironsmith_core::FilterComparison::GreaterThanOrEqual(n) => {
                            format!("is {n} or greater")
                        }
                        ironsmith_core::FilterComparison::Equal(n) => format!("is {n}"),
                        ironsmith_core::FilterComparison::LessThan(n) => {
                            format!("is less than {n}")
                        }
                        ironsmith_core::FilterComparison::LessThanOrEqual(n) => {
                            format!("is {n} or less")
                        }
                        ironsmith_core::FilterComparison::NotEqual(n) => format!("is not {n}"),
                        ironsmith_core::FilterComparison::LessThanExpr(value) => {
                            format!("is less than {}", describe_value(value))
                        }
                        ironsmith_core::FilterComparison::LessThanOrEqualExpr(value) => {
                            match value.as_ref() {
                                Value::Fixed(n) => format!("is {n} or less"),
                                value => {
                                    format!("is less than or equal to {}", describe_value(value))
                                }
                            }
                        }
                        ironsmith_core::FilterComparison::GreaterThanExpr(value) => {
                            format!("is greater than {}", describe_value(value))
                        }
                        ironsmith_core::FilterComparison::GreaterThanOrEqualExpr(value) => {
                            match value.as_ref() {
                                Value::Fixed(n) => format!("is {n} or greater"),
                                value => format!(
                                    "is greater than or equal to {}",
                                    describe_value(value)
                                ),
                            }
                        }
                        ironsmith_core::FilterComparison::EqualExpr(value) => {
                            format!("is equal to {}", describe_value(value))
                        }
                        ironsmith_core::FilterComparison::NotEqualExpr(value) => {
                            format!("is not equal to {}", describe_value(value))
                        }
                        other => format!("matches {:?}", other).to_ascii_lowercase(),
                    };
                    let possessive = if subject == "it" {
                        "its".to_string()
                    } else {
                        triggering_object_possessive()
                    };
                    return format!("{possessive} power {comparison}");
                }
                if let Some(mana_value) = &filter.mana_value {
                    let possessive = if subject == "it" {
                        "its".to_string()
                    } else {
                        triggering_object_possessive()
                    };
                    return format!(
                        "{possessive} mana value is {}",
                        describe_filter_comparison_tail(mana_value)
                    );
                }
                if stripped == "land" {
                    let noun = if card_context { "land card" } else { "land" };
                    return is_clause(noun);
                }
                if stripped == "permanent" {
                    return condition_clause(subject_part.clone(), ConditionVerb::Is, "a permanent");
                }
                if stripped == "creature" {
                    let noun = if card_context {
                        "creature card"
                    } else {
                        "creature"
                    };
                    return is_clause(noun);
                }
                if matches!(
                    stripped.as_str(),
                    "enchanted permanent"
                        | "enchanted creature"
                        | "enchanted enchantment"
                        | "enchanted artifact"
                        | "equipped permanent"
                        | "equipped creature"
                ) && let Some((quality, _)) = stripped.split_once(' ')
                {
                    return condition_clause(subject_part.clone(), ConditionVerb::Is, quality);
                }
                if filter.subtypes.len() == 1
                    && filter.zone.is_none()
                    && filter.controller.is_none()
                    && filter.owner.is_none()
                    && !filter.single_graveyard
                    && filter.card_types.is_empty()
                    && filter.all_card_types.is_empty()
                    && filter.excluded_card_types.is_empty()
                    && filter.excluded_subtypes.is_empty()
                    && filter.supertypes.is_empty()
                    && filter.excluded_supertypes.is_empty()
                    && filter.colors.is_none()
                    && filter.excluded_colors.is_empty()
                    && !filter.colorless
                    && !filter.multicolored
                    && !filter.monocolored
                    && filter.all_colors.is_none()
                    && filter.exactly_two_colors.is_none()
                    && filter.power.is_none()
                    && filter.toughness.is_none()
                    && filter.total_power_toughness.is_none()
                    && filter.mana_value.is_none()
                    && filter.with_counter.is_none()
                    && filter.without_counter.is_none()
                    && filter.name.is_none()
                    && filter.excluded_name.is_none()
                    && filter.tagged_constraints.is_empty()
                    && filter.any_of.is_empty()
                    && !filter.source
                {
                    let subtype = filter.subtypes[0].to_string();
                    return is_clause(&subtype);
                }
                return describe_implicit_tagged_object_fallback_condition("it", &desc);
                }
                format!("the tagged object '{}' matches {desc}", tag.as_str())
            }
        Condition::TaggedObjectMatchedLastKnown(tag, filter) => {
            if is_implicit_reference_tag(tag.as_str())
                && let Some(state) =
                    describe_implicit_tagged_object_state_condition_in_tense("it", filter, true)
            { return state; }
            if matches!(tag.as_str(), "equipped" | "enchanted")
                && let Some(states) = exact_attachment_state_reference(tag, filter)
            {
                return condition_clause(
                    ConditionSubject::It,
                    ConditionVerb::Was,
                    &states.join(" or "),
                );
            }
            // "If the exploited creature had power 3 or greater" (Henry Wu):
            // the exploit trigger's tagged creature is named by its action.
            if tag.as_str() == "exploited"
                && filter.demonstrative_antecedent_surface()
                    == Some(ironsmith_core::DemonstrativeAntecedentSurface::Creature)
            {
                return describe_last_known_tagged_object_condition_about(
                    tag,
                    filter,
                    Some("the exploited creature"),
                );
            }
            // "if an Aura you controlled was attached to it" (Dawn Evangel).
            if tag.as_str() == "triggering"
                && let Some(attached) = filter.with_attached_object.as_deref()
                && attached.controller.is_some()
            {
                let mut rest = filter.clone();
                rest.with_attached_object = None;
                rest.zone = None;
                if rest == ObjectFilter::default() {
                    let mut attached = attached.clone();
                    attached.zone = None;
                    let described = ironsmith_core::filter_model::with_past_tense_control(|| {
                        attached.description()
                    });
                    return format!(
                        "{} was attached to it",
                        with_indefinite_article(strip_leading_article(&described))
                    );
                }
            }
            describe_last_known_tagged_object_condition(tag, filter)
        }
        Condition::TaggedObjectIsTopOfLibrary { tag, player } => {
            // "that card is still on top of your library" (Commander Spock):
            // the parser records the controller's library only for this
            // surface; the generic owner-library reading stays for the rest.
            if is_implicit_reference_tag(tag.as_str()) && *player == PlayerFilter::You {
                "that card is still on top of your library".to_string()
            } else if is_implicit_reference_tag(tag.as_str()) {
                "it remains on top of its owner's library".to_string()
            } else {
                format!(
                    "the tagged object '{}' remains on top of its owner's library",
                    tag.as_str()
                )
            }
        }
        Condition::StableObjectIsTopOfLibrary { .. } => {
            "that card remains on top of its owner's library".to_string()
        }
        Condition::TaggedObjectWasCast(tag) => {
            if is_implicit_reference_tag(tag.as_str()) {
                condition_clause(ConditionSubject::It, ConditionVerb::Was, "cast")
            } else {
                format!("the tagged object '{}' was cast", tag.as_str())
            }
        }
        Condition::TaggedObjectIsSoulbondPaired(tag) => {
            if is_implicit_reference_tag(tag.as_str()) {
                "it's paired with a creature".to_string()
            } else {
                format!(
                    "the tagged object '{}' is paired with another creature",
                    tag.as_str()
                )
            }
        }
        Condition::PlayerTaggedObjectMatches {
            player,
            tag,
            filter,
            mode,
        } => {
            let sacrifice_result = tag.kind().is_result_of(crate::tag::TagRole::Sacrificed)
                || crate::cards::is_sentence_helper_tag(tag.as_str(), "sacrificed");
            if *mode == crate::effect::TaggedObjectMatchMode::LastKnown
                && (!sacrifice_result || filter.demonstrative_antecedent_surface().is_some())
            {
                let object_text = filter
                    .demonstrative_antecedent_surface()
                    .map(ironsmith_core::DemonstrativeAntecedentSurface::phrase)
                    .unwrap_or("that object");
                return format!(
                    "{} controlled {object_text}",
                    describe_player_filter(player)
                );
            }
            if *mode == crate::effect::TaggedObjectMatchMode::CurrentOrLastKnown
                && filter.zone == Some(Zone::Hand)
                && filter.prior_effect_action_surface()
                    == Some(crate::effect::PriorEffectAction::Returned)
            {
                return format!(
                    "{} {}",
                    describe_player_filter(player),
                    describe_returned_to_hand_this_way_predicate(player, filter)
                );
            }
            let action = tag_action_from_name(tag)
                .or_else(|| sacrifice_result.then_some("sacrificed"));
            if filter.zone == Some(Zone::Hand) && action.is_none_or(|action| action == "put") {
                // "If you put an artifact card into your hand this way"
                // (Chrome Courier, Town Greeter): the remembered card set is
                // checked for a member that now is in that player's hand.
                let object = describe_nonbattlefield_card_filter_without_zone(filter, Zone::Hand);
                format!(
                    "{} put {} into {} hand this way",
                    describe_player_filter(player),
                    with_indefinite_article(strip_leading_article(&object)),
                    describe_possessive_player_filter(player),
                )
            } else if let Some(action) = action {
                let object_text = describe_player_tagged_object_text(tag, filter);
                let destination = if action == "put" && filter.zone == Some(Zone::Battlefield) {
                    " onto the battlefield"
                } else {
                    ""
                };
                let text = format!(
                    "{} {} {}{} this way",
                    describe_player_filter(player),
                    action,
                    object_text,
                    destination
                );
                if tag.kind().is_named(crate::tag::TagRole::Discarded) {
                    that_player_condition_clause(
                        player,
                        ConditionVerb::Did { past: "discarded", base: "discard" },
                        &format!("{object_text}{destination} this way"),
                        text,
                    )
                } else {
                    text
                }
            } else {
                format!(
                    "{} had the tagged object '{}' matching {}",
                    describe_player_filter(player),
                    tag.as_str(),
                    filter.description()
                )
            }
        }
        Condition::PlayerTaggedObjectEnteredBattlefieldThisTurn { player, tag } => {
            // The object just returned to the battlefield: "If it entered
            // under your control, ..." (Hallowed Respite, Phelia).
            if tag.kind().is_result_of(crate::tag::TagRole::Returned) {
                format!(
                    "it entered under {} control",
                    describe_possessive_player_filter(player)
                )
            } else if let Some(action) = tag_action_from_name(tag) {
                format!("{} {} it this way", describe_player_filter(player), action)
            } else if is_implicit_reference_tag(tag.as_str()) {
                // "If it entered under your control, ..." (Hallowed Respite,
                // Phelia, Exuberant Shepherd).
                format!(
                    "it entered under {} control",
                    describe_possessive_player_filter(player)
                )
            } else {
                format!(
                    "{} had the tagged object '{}' enter the battlefield under their control this turn",
                    describe_player_filter(player),
                    tag.as_str()
                )
            }
        }
        Condition::PlayerOwnsCardNamedInZones { player, name, zones } => {
            let subject = describe_player_filter(player);
            let possessive = describe_possessive_player_filter(player);
            let mut zone_phrases = Vec::new();
            for zone in zones {
                match zone {
                    Zone::Exile => zone_phrases.push("in exile".to_string()),
                    Zone::Hand => zone_phrases.push(format!("in {possessive} hand")),
                    Zone::Graveyard => zone_phrases.push(format!("in {possessive} graveyard")),
                    Zone::Library => zone_phrases.push(format!("in {possessive} library")),
                    Zone::Battlefield => zone_phrases.push("on the battlefield".to_string()),
                    Zone::Stack => zone_phrases.push("on the stack".to_string()),
                    Zone::Command => zone_phrases.push("in the command zone".to_string()),
                    Zone::Ante => zone_phrases.push("in ante".to_string()),
                    Zone::OutsideGame => zone_phrases.push("outside the game".to_string()),
                }
            }
            let zones_text = join_with_and(&zone_phrases);
            format!(
                "{} {} a card named {} {}",
                subject,
                player_verb(&subject, "own", "owns"),
                name,
                zones_text
            )
        }
        Condition::FirstTimeThisTurn => "this is the first time this ability triggered this turn"
            .to_string(),
        Condition::SourceFirstCrewedThisTurn => {
            format!("this is the first time {this_src} was crewed this turn", this_src = ironsmith_core::filter_model::this_src()).to_string()
        }
        Condition::ThisAbilityActivatedThisTurnAtLeast(count) => format!(
            "this ability has been activated {} or more times this turn", small_number_word(*count).unwrap_or_else(|| count.to_string())
        ),
        Condition::ThisAbilityResolvedThisTurnExactly(count) => format!(
            "this is the {} time this ability has resolved this turn",
            ordinal_number_word(*count)
        ),
        Condition::MaxTriggersPerObject(limit) => format!("this ability has triggered fewer than {limit} times"),
        Condition::MaxTimesEachTurn(limit) => {
            format!("this ability has triggered fewer than {limit} times this turn")
        }
        Condition::DoThisMaxTimesEachTurn(limit) => {
            format!("this effect has been used fewer than {limit} times this turn")
        }
        Condition::CombatParticipant(condition) => match condition {
            ironsmith_core::CombatParticipantCondition::YouAreDefendingPlayer => "you're the defending player",
            ironsmith_core::CombatParticipantCondition::AttackingPlayerAttackedYouOrYourPlaneswalker => "they attacked you and/or a planeswalker you control",
            ironsmith_core::CombatParticipantCondition::AttackingPlayerIsNotAttackingYou => "they aren't attacking you",
            ironsmith_core::CombatParticipantCondition::AnyAttackedPlayerIsPoisoned => "one or more players being attacked are poisoned",
            ironsmith_core::CombatParticipantCondition::TriggeringCreatureAttacksMostLifePlayer => "it's attacking the player with the most life or tied for most life",
            ironsmith_core::CombatParticipantCondition::AttackingPlayerHasUnattackedOtherOpponent => "that player has another opponent who isn't being attacked",
        }.into(),
        Condition::TriggeringEventCausedBy { controller, effect_like_only } => format!(
            "the triggering action was caused by {} controlled by {}",
            if *effect_like_only { "a spell or ability" } else { "a source" },
            describe_player_filter(controller),
        ),
        Condition::TriggeringObjectWasEnchanted => "the triggering object was enchanted".to_string(),
        Condition::TriggeringObjectBecameTappedFirstTimeThisTurn => {
            "it's the first time that object has become tapped this turn".to_string()
        }
        Condition::TriggeringObjectTappedForAttack => {
            "it's being declared as an attacker".to_string()
        }
        Condition::TriggeringObjectWasSacrificed => condition_clause(ConditionSubject::It, ConditionVerb::Was, "sacrificed"),
        Condition::TriggeringNamedActionPaidMana {label,required} => format!("{} was spent to perform the {label} action",required.iter().map(|symbol|describe_mana_symbol(*symbol)).collect::<String>()),
        Condition::TriggeringKeywordActionIs(action) => match action {
            crate::events::KeywordActionKind::ArtSticker => "it's an art sticker".to_string(),
            crate::events::KeywordActionKind::AbilitySticker => {
                "it's an ability sticker".to_string()
            }
            crate::events::KeywordActionKind::NameSticker => "it's a name sticker".to_string(),
            crate::events::KeywordActionKind::PowerToughnessSticker => {
                "it's a power and toughness sticker".to_string()
            }
            other => format!("it's {}", other.infinitive()),
        },
        Condition::SourceChosenColorMostCommonAmong { filter, strict } => format!(
            "the chosen color is the most common color among {}{}",
            // "among nontoken permanents the chosen player controls" (Call
            // to Arms): a chosen-player set reads as a plural controlled set.
            if filter.controller == Some(PlayerFilter::ChosenPlayer) {
                let mut uncontrolled = filter.clone();
                uncontrolled.controller = None;
                format!(
                    "{} the chosen player controls",
                    pluralize_noun_phrase(uncontrolled.describe().without_article())
                )
            } else {
                filter.describe().without_article().to_string()
            },
            if *strict {
                " but isn't tied for most common"
            } else {
                " or is tied for most common"
            }
        ),
        Condition::YouCastSpellNamedThisGameAtLeast { name, count, excluding_source } => format!(
            "you've cast {}spell{} named {} this game",
            if *excluding_source && *count == 1 { "another ".to_string() }
                else if *excluding_source { format!("{count} or more other ") }
                else if *count == 1 { "a ".to_string() } else { format!("{count} or more ") },
            if *count == 1 { "" } else { "s" }, name.as_deref().unwrap_or("this spell")
        ),
        Condition::YouCycledCardNamedThisGameAtLeast { name, count } => format!(
            "you've cycled a card named {} {} or more times this game",
            name.as_deref().unwrap_or("this card"),
            count
        ),
        Condition::TriggeringObjectHadCountersPutFirstTimeThisTurn => {
            "it's the first time counters have been put on that object this turn".to_string()
        }
        Condition::TriggeringObjectHadToAttackThisCombat => {
            "that creature had to attack this combat".to_string()
        }
        Condition::YouWonTriggeringClash => "you won".to_string(),
        Condition::TriggeringObjectEnteredTransformed => {
            "that permanent entered transformed".to_string()
        }
        Condition::TriggeringAbilityManaSpentToActivateAtLeast(amount) => format!(
            "{} or more mana was spent to activate that ability",
            amount
        ),
        Condition::SourceCaseSolved => condition_clause(ConditionSubject::Source("this Case".to_string()), ConditionVerb::Is, "solved"),
        Condition::SourceClassLevelAtLeast(level) => condition_clause(
            ConditionSubject::Source("this Class".to_string()),
            ConditionVerb::Is,
            &format!("level {level} or higher"),
        ),
        Condition::SoulbondPairingPossible => "you control both this creature and that creature and both are unpaired".to_string(),
        Condition::EvolveEnteringCreatureIsLarger => "that creature's power is greater than this creature's power and/or that creature's toughness is greater than this creature's toughness".to_string(),
        Condition::TriggeringObjectHadCounters {
            counter_type,
            min_count,
        } => {
            // "it" is the condition's own referent: the triggering object, or
            // outside a trigger the target/source last known information
            // (CR 608.2h; Lost Isle Calling's exiled source).
            let counter = counter_type.description();
            if *min_count == 1 {
                format!("it had {} {counter} counter on it", if counter.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" })
            } else {
                let count = small_number_word(*min_count)
                    .unwrap_or_else(|| min_count.to_string());
                format!("it had {count} or more {counter} counters on it")
            }
        }
        Condition::ControlCreaturesTotalPowerAtLeast(power) => format!(
            "creatures you control have total power {power} or greater"
        ),
        Condition::CardInYourGraveyard { card_types, subtypes } => {
            if card_types.is_empty() && subtypes.is_empty() {
                "there is a card in your graveyard".to_string()
            } else if subtypes.is_empty() {
                let types = card_types
                    .iter()
                    .map(|t| format!("{t:?}").to_ascii_lowercase())
                    .collect::<Vec<_>>();
                format!("there is a {} card in your graveyard", join_with_or(&types))
            } else if card_types.is_empty() {
                let types = subtypes
                    .iter()
                    .map(|t| format!("{t:?}").to_ascii_lowercase())
                    .collect::<Vec<_>>();
                format!("there is an {} card in your graveyard", join_with_or(&types))
            } else {
                let card_types = card_types
                    .iter()
                    .map(|t| format!("{t:?}").to_ascii_lowercase())
                    .collect::<Vec<_>>();
                let subtypes = subtypes
                    .iter()
                    .map(|t| format!("{t:?}").to_ascii_lowercase())
                    .collect::<Vec<_>>();
                format!(
                    "there is a {} {} card in your graveyard",
                    join_with_or(&subtypes),
                    join_with_or(&card_types)
                )
            }
        }
        Condition::SourceInGraveyardWithCardsAbove {
            filter,
            directly_above: true,
            ..
        } => {
            let card = filter.description();
            condition_clause(
                ConditionSubject::Source("this card".to_string()),
                ConditionVerb::Is,
                &format!(
                    "in your graveyard with {} directly above it",
                    with_indefinite_article(&card)
                ),
            )
        }
        Condition::SourceInGraveyardWithCardsAbove { filter, count, .. } => {
            let count = small_number_word(*count).unwrap_or_else(|| count.to_string());
            let cards = crate::compiled_text::pluralize_noun_phrase_for_trigger(
                &filter.description(),
            );
            condition_clause(
                ConditionSubject::Source("this card".to_string()),
                ConditionVerb::Is,
                &format!("in your graveyard with {count} or more {cards} above it"),
            )
        }
        Condition::SourceIsInExactZone(zone) => format!(
            "this object's zone is {}",
            match zone {
                Zone::Battlefield => "the battlefield",
                Zone::Hand => "its owner's hand",
                Zone::Graveyard => "its owner's graveyard",
                Zone::Library => "its owner's library",
                Zone::Exile => "exile",
                Zone::Stack => "the stack",
                Zone::Command => "the command zone",
                Zone::Ante => "ante",
                Zone::OutsideGame => "outside the game",
            }
        ),
        Condition::SourceIsInZone(zone) => match zone {
            Zone::Hand => condition_clause(ConditionSubject::Source("this card".to_string()), ConditionVerb::Is, "in your hand"),
            Zone::Graveyard => condition_clause(ConditionSubject::Source("this card".to_string()), ConditionVerb::Is, "in your graveyard"),
            Zone::Library => condition_clause(ConditionSubject::Source("this card".to_string()), ConditionVerb::Is, "in your library"),
            Zone::Exile => condition_clause(ConditionSubject::Source("this card".to_string()), ConditionVerb::Is, "exiled"),
            Zone::Command => condition_clause(ConditionSubject::Source("this card".to_string()), ConditionVerb::Is, "in the command zone"),
            Zone::Ante => condition_clause(ConditionSubject::Source("this card".to_string()), ConditionVerb::Is, "in ante"),
            Zone::OutsideGame => condition_clause(ConditionSubject::Source("this card".to_string()), ConditionVerb::Is, "outside the game"),
            Zone::Battlefield => condition_clause(ConditionSubject::Source("this object".to_string()), ConditionVerb::Is, "on the battlefield"),
            Zone::Stack => condition_clause(ConditionSubject::Source("this object".to_string()), ConditionVerb::Is, "on the stack"),
        },
        // A static "during your turn" gate (Kaito, Bane of Nightmares) is a
        // turn-ownership condition, not an activation-timing label.
        Condition::ActivationTiming(crate::ability::ActivationTiming::DuringYourTurn) => {
            "it's your turn".to_string()
        }
        Condition::ActivationTiming(timing) => {
            format!("timing restriction: {}", describe_activation_timing_window(timing))
        }
        Condition::EachCurrentDesignatedAbilityActivatedByYou { designation } => {
            format!("you have activated each of {this_perm}'s activated abilities with designation {designation}", this_perm = ironsmith_core::filter_model::this_perm())
        }
        Condition::MaxActivationsPerObject(limit) => {
            format!("this ability has been activated fewer than {limit} times on this object")
        }
        Condition::MaxActivationsPerTurn(limit) => {
            format!("this ability has been activated fewer than {limit} times this turn")
        }
        Condition::MaxActivationsPerTurnCount(_) => {
            "this ability has been activated fewer times this turn than the counted number"
                .to_string()
        }
        Condition::SourceIsEquipped => condition_clause(ConditionSubject::Source(ironsmith_core::filter_model::this_perm().to_string()), ConditionVerb::Is, "equipped"),
        Condition::SourceIsEnchanted => condition_clause(ConditionSubject::Source(ironsmith_core::filter_model::this_perm().to_string()), ConditionVerb::Is, "enchanted"),
        Condition::SourceIsMonstrous => condition_clause(ConditionSubject::Source(ironsmith_core::filter_model::this_perm().to_string()), ConditionVerb::Is, "monstrous"),
        Condition::SourceHasDealtDamageSinceEntered => condition_clause(ConditionSubject::Source(ironsmith_core::filter_model::this_perm().to_string()), ConditionVerb::HasDone, "dealt damage"),
        Condition::SourceHasDealtCombatDamageSinceEntered => {
            condition_clause(ConditionSubject::Source(ironsmith_core::filter_model::this_perm().to_string()), ConditionVerb::HasDone, "dealt combat damage")
        }
        Condition::SourceIsHarnessed => condition_clause(ConditionSubject::Source(ironsmith_core::filter_model::this_perm().to_string()), ConditionVerb::Is, "harnessed"),
        Condition::SourceIsPrepared => condition_clause(ConditionSubject::Source("this creature".to_string()), ConditionVerb::Is, "prepared"),
        Condition::SourceIsRenowned => condition_clause(ConditionSubject::Source("this creature".to_string()), ConditionVerb::Is, "renowned"),
        Condition::EnchantedPermanentIsCreature => {
            "enchanted permanent is a creature".to_string()
        }
        Condition::EnchantedPermanentIsLand => "enchanted permanent is a land".to_string(),
        Condition::EnchantedPermanentIsEquipment => {
            "enchanted permanent is an equipment".to_string()
        }
        Condition::EnchantedPermanentIsVehicle => {
            "enchanted permanent is a vehicle".to_string()
        }
        Condition::EquippedCreatureTapped => "equipped creature is tapped".to_string(),
        Condition::EquippedCreatureUntapped => "equipped creature is untapped".to_string(),
        Condition::EquippedCreatureAttacking => "equipped creature is attacking".to_string(),
        Condition::CountComparison {
            display,
            count,
            comparison,
        } => ironsmith_core::semantic_audit::authored(display.as_deref()).map(|s| s.to_string()).unwrap_or_else(|| {
            // An undisplayed count over a described object set still has a
            // structural reading ("at least two other creatures that attacked
            // this combat"); never leak the internal label.
            if let crate::static_abilities::AnthemCountExpression::MatchingFilter(filter) = count {
                // "it doesn't have the same name as another creature you
                // control or a creature card in your graveyard" (Guardian
                // Project): no member of any listed set shares the
                // referenced object's name.
                if matches!(
                    comparison,
                    ironsmith_core::Comparison::Equal(0)
                        | ironsmith_core::Comparison::LessThanOrEqual(0)
                        | ironsmith_core::Comparison::LessThan(1)
                ) && filter.any_of.len() >= 2
                    && {
                        let mut outer = filter.clone();
                        outer.any_of.clear();
                        outer.union_surface = Default::default();
                        outer == ObjectFilter::default()
                    }
                    && let Some(alternatives) = filter
                        .any_of
                        .iter()
                        .map(|member| {
                            let mut rest = member.clone();
                            let mut shares_name = false;
                            let mut other = false;
                            for constraint in std::mem::take(&mut rest.tagged_constraints) {
                                if constraint.tag.as_str() != "__it__" {
                                    return None;
                                }
                                match constraint.relation {
                                    crate::filter::TaggedOpbjectRelation::SameNameAsTagged => {
                                        shares_name = true;
                                    }
                                    crate::filter::TaggedOpbjectRelation::IsNotTaggedObject => {
                                        other = true;
                                    }
                                    _ => return None,
                                }
                            }
                            if !shares_name {
                                return None;
                            }
                            rest.other |= other;
                            let described = rest.description();
                            Some(with_indefinite_article(&described))
                        })
                        .collect::<Option<Vec<_>>>()
                {
                    return format!(
                        "it doesn't have the same name as {}",
                        join_with_or(&alternatives)
                    );
                }
                // "a card with the same name is in a graveyard or a nontoken
                // permanent with the same name is on the battlefield" (Bazaar
                // of Wonders): an existence count over objects sharing the
                // referenced object's name.
                if matches!(comparison, ironsmith_core::Comparison::GreaterThanOrEqual(1))
                    && let [constraint] = filter.tagged_constraints.as_slice()
                    && constraint.tag.as_str() == "__it__"
                    && constraint.relation == crate::filter::TaggedOpbjectRelation::SameNameAsTagged
                {
                    let mut rest = filter.clone();
                    rest.tagged_constraints.clear();
                    rest.zone = None;
                    rest.union_surface = Default::default();
                    let nontoken = std::mem::take(&mut rest.nontoken);
                    let location = match filter.zone {
                        Some(Zone::Graveyard) if !nontoken => Some(("card", "in a graveyard")),
                        Some(Zone::Battlefield) => Some((
                            if nontoken { "nontoken permanent" } else { "permanent" },
                            "on the battlefield",
                        )),
                        _ => None,
                    };
                    // "if it has the same name as a permanent" (Retraced
                    // Image): any permanent shares the referenced card's name.
                    if rest == ObjectFilter::default()
                        && !nontoken
                        && filter.zone == Some(Zone::Battlefield)
                    {
                        return condition_clause(ConditionSubject::It, ConditionVerb::Has, "the same name as a permanent");
                    }
                    if rest == ObjectFilter::default()
                        && let Some((noun, place)) = location
                    {
                        return format!("{} with the same name is {place}", with_indefinite_article(noun));
                    }
                }
                let objects =
                    pluralize_noun_phrase(filter.describe().without_article());
                // "you control a legendary creature" / "you control two or
                // more Elves": a battlefield count over your own permanents.
                let controls = match filter.controller {
                    Some(PlayerFilter::You) => Some("you control"),
                    Some(PlayerFilter::Opponent) => Some("an opponent controls"),
                    _ => None,
                };
                if let Some(controls) = controls
                    && filter.zone == Some(Zone::Battlefield)
                    && matches!(
                        comparison,
                        ironsmith_core::Comparison::LessThanOrEqual(0)
                            | ironsmith_core::Comparison::LessThan(1)
                            | ironsmith_core::Comparison::Equal(_)
                    )
                {
                    let mut base = filter.clone();
                    base.controller = None;
                    base.zone = None;
                    let description = base.describe();
                    let noun = description.without_article();
                    return match comparison {
                        ironsmith_core::Comparison::Equal(n) => {
                            let amount = ironsmith_core::cardinal_word(*n as u32)
                                .unwrap_or_else(|| n.to_string());
                            let objects = if *n == 1 {
                                noun.to_string()
                            } else {
                                pluralize_relative_object_phrase(noun)
                            };
                            format!("{controls} exactly {amount} {objects}")
                        }
                        _ => format!("{controls} no {}", pluralize_relative_object_phrase(noun)),
                    };
                }
                if let ironsmith_core::Comparison::GreaterThanOrEqual(n) = comparison
                    && *n > 0
                    && filter.zone == Some(Zone::Battlefield)
                    && let Some(controls) = controls
                {
                    let mut base = filter.clone();
                    base.controller = None;
                    base.zone = None;
                    let description = base.description();
                    // The one enchanted / equipped object is definite: "you
                    // control enchanted creature" (Mishra's Domination).
                    let definite_attachment_tag = filter.tagged_constraints.len() == 1
                        && filter.tagged_constraints.iter().all(|constraint| {
                            constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                                && matches!(constraint.tag.as_str(), "enchanted" | "equipped")
                        });
                    if *n == 1
                        && definite_attachment_tag
                        && let Some(noun) = strip_indefinite_article(&description)
                            .strip_prefix(&format!("{} ", filter.tagged_constraints[0].tag.as_str()))
                            .filter(|noun| !noun.contains(' '))
                    {
                        return format!(
                            "{controls} {} {noun}",
                            filter.tagged_constraints[0].tag.as_str()
                        );
                    }
                    if *n == 1
                        && let Some(commander) = base.possessive_commander_description()
                    {
                        return format!("{controls} {commander}");
                    }
                    if *n == 1 {
                        let described = with_indefinite_article(&description);
                        return format!("{controls} {described}");
                    }
                    let amount = ironsmith_core::cardinal_word(*n as u32)
                        .unwrap_or_else(|| n.to_string());
                    return format!(
                        "{controls} {amount} or more {}",
                        pluralize_relative_object_phrase(strip_indefinite_article(&description))
                    );
                }
                // "an artifact entered the battlefield under your control this
                // turn" / "two or more nonland permanents entered ...": an
                // entry-history count reads with the entry as its verb.
                if filter.entered_battlefield_this_turn
                    && let ironsmith_core::Comparison::GreaterThanOrEqual(n) = comparison
                    && *n > 0
                {
                    // "this planeswalker entered this turn" (The Wandering
                    // Emperor): the source itself, named by its own kind.
                    let bare = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                        entered_battlefield_this_turn: false,
                        source: false,
                        source_surface: None,
                        zone: None,
                        ..ironsmith_core::filter_model::ObjectFilterFields::from(filter.clone())
                    });
                    if *n == 1 && filter.source && bare == ObjectFilter::default() {
                        return format!(
                            "{} entered this turn",
                            ironsmith_core::filter_model::this_perm()
                        );
                    }
                    let description = filter.describe();
                    let noun = description.without_article();
                    if let Some((head, tail)) = noun.split_once(" that entered ")
                        && !head.is_empty()
                    {
                        if *n == 1 {
                            let head = with_indefinite_article(head);
                            return format!("{head} entered {tail}");
                        }
                        let amount = ironsmith_core::cardinal_word(*n as u32)
                            .unwrap_or_else(|| n.to_string());
                        return format!(
                            "{amount} or more {} entered {tail}",
                            pluralize_noun_phrase(head)
                        );
                    }
                }
                // "there are two or more creature cards in your graveyard" /
                // "there are thirteen or more creatures on the battlefield":
                // a verbless count over a zone reads as an existential.
                if let ironsmith_core::Comparison::GreaterThanOrEqual(n) = comparison
                    && *n > 0
                {
                    let description = filter.description();
                    let noun = strip_indefinite_article(&description).trim().to_string();
                    let in_zone = matches!(
                        filter.zone,
                        Some(Zone::Graveyard | Zone::Hand | Zone::Library | Zone::Exile)
                    ) && noun.contains(" in ");
                    // A combat state already places the objects.
                    let on_battlefield = filter.zone == Some(Zone::Battlefield)
                        && filter.controller.is_none()
                        && !(filter.attacking
                            || filter.attacking_alone
                            || filter.attacking_battle
                            || filter.nonattacking
                            || filter.blocking
                            || filter.blocking_alone
                            || filter.nonblocking);
                    if in_zone || on_battlefield {
                        let tail = if on_battlefield { " on the battlefield" } else { "" };
                        if *n == 1 {
                            let described = with_indefinite_article(&noun);
                            return format!("there is {described}{tail}");
                        }
                        let amount = ironsmith_core::cardinal_word(*n as u32)
                            .unwrap_or_else(|| n.to_string());
                        return format!("there are {amount} or more {objects}{tail}");
                    }
                }
                // "if it has the same name as a permanent" (Retraced Image):
                // some permanent shares the referenced card's name.
                if let ironsmith_core::Comparison::GreaterThanOrEqual(1) = comparison
                    && filter.zone == Some(Zone::Battlefield)
                    && let [constraint] = filter.tagged_constraints.as_slice()
                    && constraint.relation == crate::filter::TaggedOpbjectRelation::SameNameAsTagged
                    && is_implicit_reference_tag(constraint.tag.as_str())
                    && {
                        let mut rest = filter.clone();
                        rest.zone = None;
                        rest.tagged_constraints.clear();
                        rest == ObjectFilter::default()
                    }
                {
                    return condition_clause(ConditionSubject::It, ConditionVerb::Has, "the same name as a permanent");
                }
                // "there are no cards in your library" (Living Conundrum): a
                // zero count over a library or graveyard is an existential.
                if matches!(
                    comparison,
                    ironsmith_core::Comparison::Equal(0)
                        | ironsmith_core::Comparison::LessThanOrEqual(0)
                        | ironsmith_core::Comparison::LessThan(1)
                ) && matches!(filter.zone, Some(Zone::Graveyard | Zone::Library))
                    && filter.describe().without_article().contains(" in ")
                {
                    return format!("there are no {objects}");
                }
                // "if it has the same name as one of the cards exiled with
                // this artifact" (Spellweaver Helix): some card linked to the
                // source shares the referenced card's name.
                if let ironsmith_core::Comparison::GreaterThanOrEqual(1) = comparison
                    && filter.zone == Some(Zone::Exile)
                    && let [linked, same_name] = filter.tagged_constraints.as_slice()
                    && linked.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                    && linked.tag.as_str() == crate::tag::SOURCE_EXILED_TAG
                    && same_name.relation == crate::filter::TaggedOpbjectRelation::SameNameAsTagged
                    && is_implicit_reference_tag(same_name.tag.as_str())
                {
                    let mut linked_cards = filter.clone();
                    linked_cards.tagged_constraints.truncate(1);
                    let described = linked_cards.description();
                    if let Some(tail) = strip_indefinite_article(&described).strip_prefix("card ") {
                        return format!("it has the same name as one of the cards {tail}");
                    }
                }
                // "if a creature is attacking and a creature is blocking"
                // (Fated Clash): a combat status names the state, not a count.
                if let ironsmith_core::Comparison::GreaterThanOrEqual(1) = comparison
                    && filter.attacking != filter.blocking
                    && {
                        let mut rest = filter.clone();
                        rest.attacking = false;
                        rest.blocking = false;
                        rest.zone = Some(Zone::Battlefield);
                        rest == ObjectFilter::creature()
                    }
                {
                    let status = if filter.attacking { "attacking" } else { "blocking" };
                    return format!("a creature is {status}");
                }
                if let ironsmith_core::Comparison::GreaterThanOrEqual(1) = comparison {
                    return format!(
                        "at least one {}",
                        filter.describe().without_article()
                    );
                }
                if let ironsmith_core::Comparison::GreaterThanOrEqual(n) = comparison
                    && *n > 0
                {
                    let amount = ironsmith_core::cardinal_word(*n as u32)
                        .unwrap_or_else(|| n.to_string());
                    return format!("at least {amount} {objects}");
                }
                return format!("the number of {objects} {}", describe_comparison(comparison));
            }
            if ironsmith_core::semantic_audit::semantic_audit_active() {
                use crate::static_abilities::AnthemCountExpression as Count;
                return match count {
                    Count::CountersOnSource(counter_type)
                    | Count::CountersOnSourceWithSurface { counter_type, .. }
                    | Count::CountersOnSourceWithPronoun { counter_type, .. } => match comparison {
                        ironsmith_core::Comparison::GreaterThanOrEqual(1) => format!(
                            "it has a {} counter on it",
                            describe_counter_type(*counter_type)
                        ),
                        ironsmith_core::Comparison::GreaterThanOrEqual(n) if *n > 1 => format!(
                            "it has {} or more {} counters on it",
                            ironsmith_core::cardinal_word(*n as u32).unwrap_or_else(|| n.to_string()),
                            describe_counter_type(*counter_type)
                        ),
                        _ => format!(
                            "the number of {} counters on {this_perm} {}",
                            describe_counter_type(*counter_type),
                            describe_comparison(comparison)
                        , this_perm = ironsmith_core::filter_model::this_perm()),
                    },
                    // "this creature is enchanted by two or more Auras",
                    // "exactly one Aura" (Timber Paladin, Kitsune Mystic).
                    Count::AttachedToSource(filter)
                        if matches!(
                            comparison,
                            ironsmith_core::Comparison::GreaterThanOrEqual(1..)
                                | ironsmith_core::Comparison::Equal(1..)
                        ) =>
                    {
                        let (quantity, plural) = match comparison {
                            ironsmith_core::Comparison::GreaterThanOrEqual(n) if *n >= 1 => Some((
                                format!(
                                    "{} or more",
                                    ironsmith_core::cardinal_word(*n as u32).unwrap_or_else(|| n.to_string())
                                ),
                                true,
                            )),
                            ironsmith_core::Comparison::Equal(n) if *n >= 1 => Some((
                                format!(
                                    "exactly {}",
                                    ironsmith_core::cardinal_word(*n as u32).unwrap_or_else(|| n.to_string())
                                ),
                                *n != 1,
                            )),
                            _ => None,
                        }
                        .unwrap_or_default();
                        let mut attached = filter.clone();
                        if attached.zone == Some(Zone::Battlefield) {
                            attached.zone = None;
                        }
                        let description = attached.describe();
                        let noun = description.without_article();
                        let noun = if plural { pluralize_relative_object_phrase(noun) } else { noun.to_string() };
                        let mut aura = ObjectFilter::default();
                        aura.subtypes = vec![crate::types::Subtype::Aura];
                        aura.union_surface = attached.union_surface.clone();
                        if attached == aura {
                            condition_clause(
                                ConditionSubject::Source(ironsmith_core::filter_model::this_perm().to_string()),
                                ConditionVerb::Is,
                                &format!("enchanted by {quantity} {noun}"),
                            )
                        } else {
                            format!("{quantity} {noun} {} attached to {this_perm}", if plural { "are" } else { "is" }, this_perm = ironsmith_core::filter_model::this_perm())
                        }
                    }
                    other => format!(
                        "the count {} {}",
                        ironsmith_core::semantic_audit::structural_reading(other, &[]),
                        describe_comparison(comparison)
                    ),
                };
            }
            "count comparison".to_string()
        }),
        Condition::CountParity { display, even, count } => {
            ironsmith_core::semantic_audit::authored(display.as_deref())
                .map(|s| s.to_string())
                .unwrap_or_else(|| {
                    if ironsmith_core::semantic_audit::semantic_audit_active() {
                        use crate::static_abilities::AnthemCountExpression as Count;
                        let counted = match count {
                            Count::MatchingFilter(filter) => format!(
                                "the number of {}",
                                pluralize_noun_phrase(filter.describe().without_article())
                            ),
                            Count::SourcePower => format!("{this_perm}'s power", this_perm = ironsmith_core::filter_model::this_perm()).to_string(),
                            other => format!(
                                "the count {}",
                                ironsmith_core::semantic_audit::structural_reading(other, &[])
                            ),
                        };
                        return format!("{counted} is {}", if *even { "even" } else { "odd" });
                    }
                    format!("count is {}", if *even { "even" } else { "odd" })
                })
        }
        Condition::ValueIsPrime(value) => {
            let controlled_lands = ObjectFilter::land().you_control();
            if matches!(value.unhinted(), Value::Count(filter) if filter == &controlled_lands) {
                "you control a prime number of lands".to_string()
            } else {
                format!("{} is a prime number", describe_value(value))
            }
        }
        Condition::ValueComparison {
            left,
            operator,
            right,
        } => {
            // "If X is 6 or more" (The Destruction of Praxis): a threshold on
            // an authored where-X value keeps its X ahead of any reading of
            // the value's own predicate ("lands with different names").
            if left.has_surface_hint(ironsmith_core::ValueSurfaceHint::WhereXIs)
                && *operator == crate::effect::ValueComparisonOperator::GreaterThanOrEqual
                && let Value::Fixed(count) = right.unhinted()
            {
                return format!("X is {count} or more");
            }
            if let (Value::CountPlayersWithCardsInLibraryAtMost(PlayerFilter::Any, maximum),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual, Value::Fixed(1))
                = (left.unhinted(), operator, right.unhinted()) {
                let maximum = ironsmith_core::cardinal_word(*maximum).unwrap_or_else(|| maximum.to_string());
                return format!("a library has {maximum} or fewer cards in it");
            }
            if let Some(rendered) = describe_coin_result_comparison(left, *operator, right) {
                return rendered;
            }
            // "If no life is lost this way" (Blitzwing, Cruel Tormentor).
            if *operator == crate::effect::ValueComparisonOperator::Equal
                && matches!(right.unhinted(), Value::Fixed(0))
                && describe_value(left) == "the life lost this way"
            {
                return "no life is lost this way".to_string();
            }
            // "if each player has no cards in hand" (Howltooth Hollow): the
            // largest hand among all players is empty.
            if let (
                Value::MaxCardsInHand(PlayerFilter::Any),
                crate::effect::ValueComparisonOperator::Equal,
                Value::Fixed(0),
            ) = (left.unhinted(), operator, right.unhinted())
            {
                return "each player has no cards in hand".to_string();
            }
            // "if you haven't added mana with this ability this turn" (Carpet
            // of Flowers): zero prior productions by this ability.
            if let (
                Value::ThisAbilityManaProductionCountThisTurn,
                crate::effect::ValueComparisonOperator::Equal,
                Value::Fixed(0),
            ) = (left.unhinted(), operator, right.unhinted())
            {
                return "you haven't added mana with this ability this turn".to_string();
            }
            // "that player has more life than you"
            if let (
                Value::LifeTotal(player),
                crate::effect::ValueComparisonOperator::GreaterThan,
                Value::LifeTotal(PlayerFilter::You),
            ) = (left.unhinted(), operator, right.unhinted())
                && *player != PlayerFilter::You
            {
                return format!("{} has more life than you", describe_player_filter(player));
            }
            if let (
                Value::DraftCorrectGuessCount { card_name },
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(1),
            ) = (left.unhinted(), operator, right.unhinted())
            {
                return format!(
                    "you guessed correctly for a card named {}",
                    title_case_card_name_fragment(card_name)
                );
            }
            // "if one or more permanents were sacrificed to activate it"
            // (Ashnod the Uncaring).
            if let (
                Value::EventValue(EventValueSpec::PermanentsSacrificedToActivate),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(1),
            ) = (left.unhinted(), operator, right.unhinted())
            {
                return "one or more permanents were sacrificed to activate it".to_string();
            }
            // "if you removed two or more loyalty counters to activate it"
            // (Way of the Mind Sculptor).
            if let (
                Value::EventValue(EventValueSpec::LoyaltyCountersRemovedToActivate),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(minimum),
            ) = (left.unhinted(), operator, right.unhinted())
                && *minimum >= 1
            {
                let count_text =
                    small_number_word(*minimum as u32).unwrap_or_else(|| minimum.to_string());
                return format!(
                    "you removed {count_text} or more loyalty counters to activate it"
                );
            }
            // "if that creature was dealt excess damage this turn"
            // (Overclocked Electromancer): the triggering damage's excess.
            if let (
                Value::EventValue(EventValueSpec::ExcessDamage),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(1),
            ) = (left.unhinted(), operator, right.unhinted())
            {
                return "that creature was dealt excess damage this turn".to_string();
            }
            // The triggering die roll ("Whenever you roll a 3 or higher, ...
            // If the roll was 4 or higher, ..." (Monoxa)).
            if let (
                Value::EventValue(EventValueSpec::DieResult),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(minimum),
            ) = (left.unhinted(), operator, right.unhinted())
            {
                return format!("the roll was {minimum} or higher");
            }
            // "as long as two or more creatures died under your control this
            // turn" (Gimli, Mournful Avenger).
            if let (
                Value::CreaturesDiedThisTurnControlledBy(PlayerFilter::You),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(minimum @ 2..=20),
            ) = (left.unhinted(), operator, right.unhinted())
            {
                let count = small_number_word(*minimum as u32)
                    .unwrap_or_else(|| minimum.to_string());
                return format!("{count} or more creatures died under your control this turn");
            }
            // "If the player is your opponent" (Fevered Visions): the
            // intersection of one player with a player class, encoded as
            // `player minus (any player minus class)`, is nonempty.
            if let (
                Value::CountPlayers(PlayerFilter::Excluding { base, excluded }),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(1),
            )
            | (
                Value::CountPlayers(PlayerFilter::Excluding { base, excluded }),
                crate::effect::ValueComparisonOperator::GreaterThan,
                Value::Fixed(0),
            ) = (left.unhinted(), operator, right.unhinted())
                && let PlayerFilter::Excluding {
                    base: complement_base,
                    excluded: membership,
                } = excluded.as_ref()
                && matches!(complement_base.as_ref(), PlayerFilter::Any)
                && matches!(
                    base.as_ref(),
                    PlayerFilter::IteratedPlayer | PlayerFilter::Target(_)
                )
            {
                return format!(
                    "{} is {}",
                    describe_player_filter(base),
                    describe_player_filter(membership)
                );
            }
            // "unless one of their opponents was dealt damage this turn"
            // (Antagonism): any damage to a member of the player set.
            if let (
                Value::DamageDealtToPlayersThisTurn(players),
                crate::effect::ValueComparisonOperator::GreaterThan,
                Value::Fixed(0),
            )
            | (
                Value::DamageDealtToPlayersThisTurn(players),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(1),
            ) = (left.unhinted(), operator, right.unhinted())
            {
                let subject = describe_player_filter(players);
                return match subject.as_str() {
                    "you" => "you were dealt damage this turn".to_string(),
                    "an opponent of that player" => {
                        "one of their opponents was dealt damage this turn".to_string()
                    }
                    _ => format!("{subject} was dealt damage this turn"),
                };
            }
            // "If you controlled a modified creature as you cast this spell"
            // (Flame Discharge): existence in the cast-time control snapshot.
            if let (
                Value::Count(filter),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(1),
            )
            | (
                Value::Count(filter),
                crate::effect::ValueComparisonOperator::GreaterThan,
                Value::Fixed(0),
            ) = (left.unhinted(), operator, right.unhinted())
            {
                if is_cast_modified_creatures_snapshot_filter(filter) {
                    return "you controlled a modified creature as you cast this spell"
                        .to_string();
                }
                if let Some(subject) = cast_controlled_objects_snapshot_subject_filter(filter) {
                    return format!(
                        "you controlled {} as you cast this spell",
                        with_indefinite_article(strip_indefinite_article(
                            &describe_for_each_count_filter(&subject)
                        ))
                    );
                }
            }
            // "If you sacrificed an Angel this way" (Shilgengar): a count of
            // the cost-sacrificed object that matches a quality.
            if let (
                Value::Count(filter),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(1),
            )
            | (
                Value::Count(filter),
                crate::effect::ValueComparisonOperator::GreaterThan,
                Value::Fixed(0),
            ) = (left.unhinted(), operator, right.unhinted())
                && let [constraint] = filter.tagged_constraints.as_slice()
                && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                && constraint.tag.kind().has_role(crate::tag::TagRole::SacrificeCost)
            {
                let mut quality = filter.clone();
                quality.tagged_constraints.clear();
                quality.zone = None;
                let description = if let [subtype] = quality.subtypes.as_slice()
                    && quality.card_types.is_empty()
                {
                    subtype.to_string()
                } else {
                    quality.describe().without_article().to_string()
                };
                return format!(
                    "you sacrificed {} this way",
                    with_indefinite_article(&description)
                );
            }
            // "you have six or more unspent mana"
            if let (
                Value::UnspentMana(player),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(count),
            ) = (left.unhinted(), operator, right.unhinted())
                && *count >= 1
            {
                let count_text = number_word(*count).unwrap_or_else(|| count.to_string());
                let subject = describe_player_filter(player);
                let verb = player_verb(&subject, "have", "has");
                return format!("{subject} {verb} {count_text} or more unspent mana");
            }
            // "there are five or more mana values among cards in your
            // graveyard", "two or more unlocked doors among Rooms you
            // control", "you control seven or more lands with different
            // names": distinct-quality counts read as a plural threshold.
            if let (
                Value::DistinctManaValues(filter)
                | Value::UnlockedDoorsAmong(filter)
                | Value::DistinctNames(filter),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(count),
            ) = (left.unhinted(), operator, right.unhinted())
                && *count >= 1
            {
                let count_text = number_word(*count).unwrap_or_else(|| count.to_string());
                let name_subject;
                let subject = if matches!(left.unhinted(), Value::DistinctNames(_) | Value::UnlockedDoorsAmong(_)) {
                    name_subject = filter.without_distinct_names();
                    &name_subject
                } else {
                    filter
                };
                let plural = pluralize_noun_phrase(strip_leading_article(
                    &describe_count_filter_value_subject(subject),
                ));
                return match left.unhinted() {
                    // "If cards with five or more different mana values are
                    // exiled with Azor's Gateway" (Azor's Gateway).
                    Value::DistinctManaValues(_)
                        if plural.starts_with("cards exiled with ") =>
                    {
                        let (_, source) = plural.split_once(" exiled with ").unwrap_or_default();
                        format!(
                            "cards with {count_text} or more different mana values are exiled with {source}"
                        )
                    }
                    Value::DistinctManaValues(_) => {
                        format!("there are {count_text} or more mana values among {plural}")
                    }
                    Value::UnlockedDoorsAmong(filter) if filter.distinct_names => {
                        format!("there are {count_text} or more different names among unlocked doors of {plural}")
                    }
                    Value::UnlockedDoorsAmong(_) => {
                        format!("there are {count_text} or more unlocked doors among {plural}")
                    }
                    Value::DistinctNames(filter) if !filter.distinct_names => {
                        format!("there are {count_text} or more different names among {plural}")
                    }
                    _ => match plural.strip_suffix(" you control") {
                        // "you control five or more differently named lands"
                        // (Seven of Nine): the authored prefix form.
                        Some(objects)
                            if matches!(left.unhinted(), Value::DistinctNames(filter)
                                if filter.union_surface.differently_named_prefix()) =>
                        {
                            format!("you control {count_text} or more differently named {objects}")
                        }
                        Some(objects) => format!(
                            "you control {count_text} or more {objects} with different names"
                        ),
                        None => format!(
                            "there are {count_text} or more {plural} with different names"
                        ),
                    },
                };
            }
            // "its power is greater than each other creature's power"
            // (Selvala): strictly greater than the greatest power among every
            // other creature.
            if let (
                Value::PowerOf(_),
                crate::effect::ValueComparisonOperator::GreaterThan,
                Value::GreatestPower(filter),
            ) = (left.unhinted(), operator, right.unhinted())
                && filter.card_types == [CardType::Creature]
                && filter.controller.is_none()
                && filter.tagged_constraints.iter().any(|constraint| {
                    constraint.relation == crate::filter::TaggedOpbjectRelation::IsNotTaggedObject
                })
            {
                return format!(
                    "{} is greater than each other creature's power",
                    describe_value(left)
                );
            }
            // "an opponent has at least four more cards in hand than you"
            // (Teachings of the Archaics).
            if let (
                Value::MaxCardsInHand(PlayerFilter::Opponent),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Add(base, margin),
            ) = (left.unhinted(), operator, right.unhinted())
                && matches!(base.unhinted(), Value::CardsInHand(PlayerFilter::You))
                && let Value::Fixed(margin) = margin.unhinted()
                && *margin > 0
            {
                let margin_text = number_word(*margin).unwrap_or_else(|| margin.to_string());
                return format!(
                    "an opponent has at least {margin_text} more cards in hand than you"
                );
            }
            // "all cards exiled with this Saga share a card type" (All Good
            // Things...): at least one card type common to every object.
            if let (
                Value::CardTypesSharedByAll(filter),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(1),
            ) = (left.unhinted(), operator, right.unhinted())
            {
                let objects = pluralize_relative_object_phrase(strip_indefinite_article(
                    &filter.description(),
                ));
                return format!("all {objects} share a card type");
            }
            // "you control eight or more artifacts with the same name as one
            // another" (Mechanized Production).
            if let (
                Value::GreatestSharedNameCount(filter),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(count),
            ) = (left.unhinted(), operator, right.unhinted())
                && filter.controller == Some(PlayerFilter::You)
                && *count > 1
            {
                let mut objects = filter.clone();
                objects.controller = None;
                objects.zone = None;
                let count_text = number_word(*count).unwrap_or_else(|| count.to_string());
                return format!(
                    "you control {count_text} or more {} with the same name as one another",
                    pluralize_noun_phrase(objects.describe().without_article())
                );
            }
            // "If you lost life this way" (Mister Negative): one exact
            // participant's share of a prior life instruction.
            if let (
                Value::PriorEffectMetric { query, .. } | Value::PendingPriorEffectMetric(query),
                crate::effect::ValueComparisonOperator::GreaterThan,
                Value::Fixed(0),
            ) = (left.unhinted(), operator, right.unhinted())
                && query.player == Some(PlayerFilter::You)
                && query.filter.is_none()
                && query.action.is_none()
                && let Some(verb) = match query.metric {
                    crate::effect::EffectMetric::LifeLost => Some("lost"),
                    crate::effect::EffectMetric::LifeGained => Some("gained"),
                    _ => None,
                }
            {
                return format!("you {verb} life this way");
            }
            // "If any of those results was 10 or higher" (Farideh, Devil's
            // Chosen).
            if let (
                Value::EventValue(EventValueSpec::DieResultsAtLeast(minimum)),
                crate::effect::ValueComparisonOperator::GreaterThan,
                Value::Fixed(0),
            ) = (left.unhinted(), operator, right.unhinted())
            {
                return format!("any of those results was {minimum} or higher");
            }
            // "If X is 6 or more" (The Destruction of Praxis, Obsessive
            // Pursuit): a threshold on a where-X value keeps its X.
            if left.has_surface_hint(ironsmith_core::ValueSurfaceHint::WhereXIs)
                && *operator == crate::effect::ValueComparisonOperator::GreaterThanOrEqual
                && let Value::Fixed(count) = right.unhinted()
            {
                return format!("X is {count} or more");
            }
            // "you control seven or more lands with different names" (Field
            // of the Dead) and "you control three or more creatures that
            // share a creature type" (Littjara Kinseekers).
            if let (
                Value::DistinctNames(filter) | Value::GreatestSharedCreatureTypeCount(filter),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(count),
            ) = (left.unhinted(), operator, right.unhinted())
                && matches!(
                    filter.controller.as_ref(),
                    Some(PlayerFilter::You | PlayerFilter::Defending)
                )
                && *count > 1
            {
                let mut objects = filter.clone();
                objects.controller = None;
                objects.zone = None;
                objects.distinct_names = false;
                let count_text = number_word(*count).unwrap_or_else(|| count.to_string());
                let relation = if matches!(left.unhinted(), Value::DistinctNames(_)) {
                    "with different names"
                } else {
                    "that share a creature type"
                };
                // "at least two creatures" (Synchronized Eviction) keeps the
                // authored prefix comparison.
                let count_text =
                    if right.has_surface_hint(ironsmith_core::ValueSurfaceHint::ExplicitComparison) {
                        format!("at least {count_text}")
                    } else {
                        format!("{count_text} or more")
                    };
                return format!(
                    "{} {count_text} {} {relation}",
                    if filter.controller == Some(PlayerFilter::Defending) {
                        "defending player controls"
                    } else {
                        "you control"
                    },
                    pluralize_noun_phrase(objects.describe().without_article())
                );
            }
            // "there are five or more mana values among cards in your
            // graveyard" (Graveyard Shift).
            if let (
                Value::DistinctManaValues(filter),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(count),
            ) = (left.unhinted(), operator, right.unhinted())
                && *count > 1
            {
                let count_text = number_word(*count).unwrap_or_else(|| count.to_string());
                return format!(
                    "there are {count_text} or more mana values among {}",
                    describe_count_filter_value_subject(filter)
                );
            }
            if let Some(rendered) = describe_damage_presence_comparison(left, *operator, right) {
                return rendered;
            }
            if let (
                Value::Count(filter),
                crate::effect::ValueComparisonOperator::GreaterThan,
                Value::Count(source_filter),
            ) = (left.unhinted(), operator, right.unhinted())
                && let [subtype] = filter.subtypes.as_slice()
            {
                let expected = ObjectFilter::default()
                    .with_subtype(*subtype)
                    .in_zone(Zone::Battlefield)
                    .controlled_by(PlayerFilter::your_team());
                let mut expected_source = expected.clone();
                expected_source.source = true;
                if filter == &expected && source_filter == &expected_source {
                    return format!("your team controls another {subtype}");
                }
            }
            if right.has_surface_hint(ironsmith_core::ValueSurfaceHint::IndefiniteCounterPresence)
                && let (Value::CountersOn(spec, Some(counter)), crate::effect::ValueComparisonOperator::GreaterThanOrEqual, Value::Fixed(1)) = (left.unhinted(), operator, right.unhinted())
            {
                return format!("{} has {} counter on it", describe_choose_spec(spec), with_indefinite_article(&counter.description()));
            }
            if let Some(rendered) = describe_player_quantity_comparison(left, *operator, right) {
                return rendered;
            }
            let mut sole_creature_card = ObjectFilter::creature()
                .in_zone(Zone::Graveyard)
                .owned_by(PlayerFilter::You);
            sole_creature_card.set_explicit_card_noun(true);
            sole_creature_card.set_explicit_card_type_noun(Some(CardType::Creature));
            if matches!(
                (left.unhinted(), operator, right.unhinted()),
                (
                    Value::Count(filter),
                    crate::effect::ValueComparisonOperator::Equal,
                    Value::Fixed(1),
                ) if filter == &sole_creature_card
            ) {
                return condition_clause(ConditionSubject::Source("this card".to_string()), ConditionVerb::Is, "the only creature card in your graveyard");
            }
            if matches!(
                (left.unhinted(), operator, right.unhinted()),
                (
                    Value::CountersOn(spec, None),
                    crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                    Value::Fixed(1),
                ) if matches!(
                    spec.base(),
                    ChooseSpec::Tagged(tag)
                        if tag.as_str() == "triggering" || tag.kind().is_result_of(crate::tag::TagRole::Destroyed)
                )
            ) {
                // The object left the battlefield earlier (it was destroyed
                // or triggered by leaving), so its counters are read from
                // last known information: "if that artifact had counters on it".
                return "it had counters on it".to_string();
            }
            if left.has_surface_hint(ValueSurfaceHint::AnotherLandEnteredThisTurn)
                && let (
                    Value::LandsEnteredBattlefieldThisTurn(player),
                    crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                    Value::Fixed(2),
                ) = (left.unhinted(), operator, right.unhinted())
            {
                let subject = describe_player_filter(player);
                let possessive = if subject == "you" { "your" } else { "their" };
                return format!(
                    "{subject} had another land enter the battlefield under {possessive} control this turn"
                );
            }
            if let (
                Value::ManaFromSourceSpentToCastThisSpell {
                    source_filter,
                    include_source_noun,
                    reference,
                },
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(amount),
            ) = (left.unhinted(), operator, right.unhinted())
                && *amount >= 1
            {
                let mut source = source_filter.description();
                if *include_source_noun {
                    source.push_str(" source");
                }
                if source_filter.name.is_none()
                    && source_filter.specific.is_none()
                    && !source_filter.source
                {
                    source = ensure_indefinite_article(&source);
                }
                let action = format!("{} {}", reference.payment_verb(), reference.text());
                if *amount == 1 {
                    return format!("mana from {source} was spent to {action}");
                }
                let source = pluralize_noun_phrase(strip_indefinite_article(&source));
                let amount = u32::try_from(*amount)
                    .ok()
                    .and_then(small_number_word)
                    .unwrap_or_else(|| amount.to_string());
                return format!(
                    "{amount} or more mana from {source} was spent to {action}"
                );
            }
            let triggering = |spec: &ChooseSpec| {
                matches!(spec.base(), ChooseSpec::Tagged(tag) if tag.as_str() == "triggering")
            };
            if let (
                Value::ManaSpentToCastTriggeringObject | Value::ManaSpentToCast(_),
                crate::effect::ValueComparisonOperator::LessThan,
                Value::ManaValueOf(spec),
            ) = (left.unhinted(), operator, right.unhinted())
                && triggering(spec)
                && match left.unhinted() {
                    Value::ManaSpentToCast(cast) => triggering(cast),
                    _ => true,
                }
            {
                return "the amount of mana spent to cast it was less than its mana value"
                    .to_string();
            }
            // "Counter target spell. If the amount of mana spent to cast that
            // spell was less than its mana value, ..." (Unravel): the
            // countered spell is checked by last-known information.
            if let (
                Value::ManaSpentToCast(cast),
                crate::effect::ValueComparisonOperator::LessThan,
                Value::ManaValueOf(spec),
            ) = (left.unhinted(), operator, right.unhinted())
                && let ChooseSpec::Tagged(cast_tag) = cast.base()
                && let ChooseSpec::Tagged(value_tag) = spec.base()
                && cast_tag == value_tag
                && this_way_action_from_tag(cast_tag) == Some("countered")
            {
                return "the amount of mana spent to cast that spell was less than its mana value"
                    .to_string();
            }
            // An object an earlier instruction acted on ("Destroy target
            // creature. If its mana value was 3 or less, ...") is checked by
            // last-known information, so the comparison reads in past tense.
            if let Value::ManaValueOf(spec) = left.unhinted()
                && let ChooseSpec::Tagged(tag) = spec.base()
                && this_way_action_from_tag(tag).is_some()
                && let Value::Fixed(count) = right.unhinted()
            {
                let bound = match operator {
                    crate::effect::ValueComparisonOperator::GreaterThanOrEqual => {
                        Some(format!("{count} or greater"))
                    }
                    crate::effect::ValueComparisonOperator::LessThanOrEqual => {
                        Some(format!("{count} or less"))
                    }
                    crate::effect::ValueComparisonOperator::Equal => Some(count.to_string()),
                    _ => None,
                };
                if let Some(bound) = bound {
                    return format!("its mana value was {bound}");
                }
            }
            if let Value::ManaValueOf(spec) = left.unhinted()
                && spec.is_target()
            {
                if let Value::Fixed(count) = right.unhinted() {
                    match operator {
                        crate::effect::ValueComparisonOperator::GreaterThanOrEqual => {
                            return format!("its mana value is {count} or greater");
                        }
                        crate::effect::ValueComparisonOperator::LessThanOrEqual => {
                            return format!("its mana value is {count} or less");
                        }
                        _ => {}
                    }
                }
                let comparison = match operator {
                    crate::effect::ValueComparisonOperator::GreaterThan => "is greater than",
                    crate::effect::ValueComparisonOperator::GreaterThanOrEqual => {
                        "is greater than or equal to"
                    }
                    crate::effect::ValueComparisonOperator::Equal => "is equal to",
                    crate::effect::ValueComparisonOperator::LessThan => "is less than",
                    crate::effect::ValueComparisonOperator::LessThanOrEqual => {
                        "is less than or equal to"
                    }
                    crate::effect::ValueComparisonOperator::NotEqual => "is not equal to",
                };
                return format!(
                    "its mana value {comparison} {}",
                    describe_value(right)
                );
            }
            if let Value::TurnHistoryCount(query) = left.unhinted()
                && let Some(rendered) =
                    describe_turn_history_value_comparison(query, *operator, right)
            {
                return rendered;
            }
            if let Some(rendered) =
                describe_phase_step_value_comparison(left, *operator, right)
            {
                return rendered;
            }
            if let (
                Value::Count(filter),
                crate::effect::ValueComparisonOperator::Equal,
                Value::Fixed(0),
            ) = (left, operator, right)
                && *filter == ObjectFilter::creature().in_zone(Zone::Battlefield)
            {
                return "no creatures are on the battlefield".to_string();
            }
            // "a creature has a -1/-1 counter on it" (Tenacious Hunter).
            if let (
                Value::Count(filter),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(1),
            ) = (left.unhinted(), operator, right.unhinted())
                && filter.zone == Some(Zone::Battlefield)
                && filter.controller.is_none()
                && filter.card_types == [CardType::Creature]
                && filter.subtypes.is_empty()
                && let Some(crate::filter::CounterConstraint::Typed(counter_type)) =
                    &filter.with_counter
            {
                return format!(
                    "a creature has {} on it",
                    with_indefinite_article(&format!("{} counter", counter_type.description()))
                );
            }
            // "no opponent controls a white or blue creature" (Skittish Kavu):
            // the battlefield-population lowering counts opponents' matches.
            if let (
                Value::Count(filter),
                crate::effect::ValueComparisonOperator::Equal,
                Value::Fixed(0),
            ) = (left.unhinted(), operator, right.unhinted())
                && filter.zone == Some(Zone::Battlefield)
                && filter.controller == Some(PlayerFilter::Opponent)
            {
                let mut controlled = filter.clone();
                controlled.zone = None;
                controlled.controller = None;
                return format!(
                    "no opponent controls {}",
                    with_indefinite_article(&controlled.description())
                );
            }
            if let Some(rendered) = describe_happily_value_comparison(left, *operator, right) {
                return rendered;
            }
            if let (
                Value::Speed(PlayerFilter::You),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(4),
            ) = (left, operator, right)
            {
                return "you have max speed".to_string();
            }
            if let (
                Value::LifeLostThisTurn(player),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(count),
            ) = (left, operator, right)
            {
                // "you've lost life this turn": a threshold of one is presence.
                if *count <= 1 {
                    let subject = describe_player_filter(player);
                    // A declared target player is referred back to by its
                    // pronoun ("choose target opponent. If they lost life
                    // this turn, ..." — Thought-Stalker Warlock); oracle
                    // third-person presence reads "<player> lost life".
                    let have = if subject == "you" {
                        "you've".to_string()
                    } else if matches!(player, PlayerFilter::Target(_)) {
                        "they".to_string()
                    } else {
                        subject.clone()
                    };
                    return format!("{have} lost life this turn");
                }
                return format!(
                    "{} lost {} or more life this turn",
                    describe_player_filter(player),
                    count
                );
            }
            if let (
                Value::CreaturesDiedThisTurnControlledBy(player),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(1),
            ) = (left, operator, right)
            {
                return format!(
                    "a creature died under {} control this turn",
                    describe_possessive_player_filter(player)
                );
            }
            if let (
                Value::LifeTotal(player),
                crate::effect::ValueComparisonOperator::Equal,
                Value::Fixed(count),
            ) = (left, operator, right)
            {
                let subject = describe_player_filter(player);
                return format!(
                    "{} {} exactly {count} life",
                    subject,
                    player_verb(&subject, "have", "has")
                );
            }
            if let (
                Value::LifeTotal(player),
                crate::effect::ValueComparisonOperator::LessThanOrEqual,
                Value::Fixed(count),
            ) = (left, operator, right)
            {
                let subject = describe_player_filter(player);
                return format!(
                    "{} {} {count} or less life",
                    subject,
                    player_verb(&subject, "have", "has")
                );
            }
            if let (
                Value::CardsInGraveyard(player),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(count),
            ) = (left, operator, right)
            {
                let subject = describe_player_filter(player);
                let count_text = small_number_word(*count as u32)
                    .unwrap_or_else(|| count.to_string());
                let graveyard = match player {
                    PlayerFilter::You => "your graveyard".to_string(),
                    PlayerFilter::Opponent | PlayerFilter::Any | PlayerFilter::NotYou => {
                        "their graveyard".to_string()
                    }
                    _ => format!(
                        "{} graveyard",
                        describe_possessive_graveyard_owner_filter(player)
                    ),
                };
                return format!(
                    "{} {} {} or more cards in {}",
                    subject,
                    player_verb(&subject, "have", "has"),
                    count_text,
                    graveyard
                );
            }
            // "an opponent is poisoned" / "an opponent has three or more
            // poison counters": at least one matching player exists.
            if let (
                Value::CountPlayersWithPoisonCountersAtLeast(player, minimum),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(1),
            ) = (left.unhinted(), operator, right.unhinted())
                && *minimum >= 1
            {
                let subject = match player {
                    PlayerFilter::Opponent => "an opponent".to_string(),
                    PlayerFilter::Any => "a player".to_string(),
                    other => describe_player_filter(other),
                };
                if *minimum == 1 {
                    return format!("{subject} is poisoned");
                }
                let count_text =
                    small_number_word(*minimum).unwrap_or_else(|| minimum.to_string());
                return format!("{subject} has {count_text} or more poison counters");
            }
            if let (
                Value::PlayerCounters(player, CounterType::Poison),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(count),
            ) = (left.unhinted(), operator, right.unhinted())
                && *count >= 0
            {
                let subject = describe_player_filter(player);
                let count_text =
                    small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
                return that_player_condition_clause(
                    player,
                    ConditionVerb::Has,
                    &format!("{count_text} or more poison counters"),
                    format!(
                        "{} {} {} or more poison counters",
                        subject,
                        player_verb(&subject, "have", "has"),
                        count_text
                    ),
                );
            }
            if let (
                Value::SurfaceHinted { value, hints },
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(count),
            ) = (left, operator, right)
                && hints.contains(&ironsmith_core::ValueSurfaceHint::SimplePastCardsDrawn)
                && matches!(value.as_ref(), Value::MaxCardsDrawnThisTurn(PlayerFilter::You))
                && *count >= 0
            {
                let count_text =
                    small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
                return format!("you drew {count_text} or more cards this turn");
            }
            if let (
                Value::MaxCardsDrawnThisTurn(player),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(count),
            ) = (left, operator, right)
                && *count >= 0
            {
                let count_text =
                    small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
                let subject = match player {
                    PlayerFilter::You => "you've".to_string(),
                    PlayerFilter::Opponent | PlayerFilter::NotYou => "an opponent has".to_string(),
                    PlayerFilter::Any => "a player has".to_string(),
                    _ => {
                        let described = describe_player_filter(player);
                        format!("{} {}", described, player_verb(&described, "have", "has"))
                    }
                };
                return format!("{subject} drawn {count_text} or more cards this turn");
            }
            if let (
                Value::MaxDiceRolledThisTurn(player),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(count),
            ) = (left.unhinted(), operator, right.unhinted())
                && *count >= 0
            {
                let count_text =
                    small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
                let subject = match player {
                    PlayerFilter::You => "you've".to_string(),
                    PlayerFilter::Opponent | PlayerFilter::NotYou => {
                        "an opponent has".to_string()
                    }
                    PlayerFilter::Any => "a player has".to_string(),
                    _ => {
                        let described = describe_player_filter(player);
                        format!("{} {}", described, player_verb(&described, "have", "has"))
                    }
                };
                return format!("{subject} rolled {count_text} or more dice this turn");
            }
            // "if the card has no delay counters on it" (Ertai's Meddling):
            // a typed counter total equal to zero is the absence of that kind.
            if let (
                Value::CountersOn(spec, Some(counter_type)),
                crate::effect::ValueComparisonOperator::Equal,
                Value::Fixed(0),
            ) = (left, operator, right)
            {
                return format!(
                    "{} has no {} counters on it",
                    describe_choose_spec(spec),
                    counter_type.description()
                );
            }
            if let (
                Value::CountersOn(spec, Some(counter_type)),
                crate::effect::ValueComparisonOperator::LessThan,
                Value::Fixed(count),
            ) = (left, operator, right)
                && *count >= 0
            {
                let count_text =
                    small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
                return format!(
                    "{} has fewer than {} {} counters on it",
                    describe_choose_spec(spec),
                    count_text,
                    counter_type.description()
                );
            }
            // "if it has exactly four +1/+1 counters on it" (Ayara's
            // Oathsworn): a typed counter total equal to a positive number.
            if let (
                Value::CountersOn(spec, Some(counter_type)),
                crate::effect::ValueComparisonOperator::Equal,
                Value::Fixed(count),
            ) = (left.unhinted(), operator, right.unhinted())
                && *count >= 1
            {
                let count_text =
                    small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
                return format!(
                    "{} has exactly {} {} {} on it",
                    describe_choose_spec(spec),
                    count_text,
                    counter_type.description(),
                    if *count == 1 { "counter" } else { "counters" }
                );
            }
            if let (
                Value::CountersOn(spec, Some(counter_type)),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(count),
            ) = (left, operator, right)
                && *count >= 0
            {
                let count_text =
                    small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
                return format!(
                    "{} has {} or more {} counters on it",
                    describe_choose_spec(spec),
                    count_text,
                    counter_type.description()
                );
            }
            // "as long as Ezio has two or more counters on it": any-kind
            // counter total on one object.
            if let (
                Value::CountersOn(spec, None),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(count),
            ) = (left.unhinted(), operator, right.unhinted())
                && *count >= 1
                && !left.has_surface_hint(ValueSurfaceHint::CountersAmong)
                && !matches!(spec.unhinted(), ChooseSpec::All(_))
            {
                let count_text =
                    small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
                return format!(
                    "{} has {} or more counters on it",
                    describe_choose_spec(spec),
                    count_text
                );
            }
            if let (
                Value::Count(filter),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(count),
            ) = (left, operator, right)
                && is_source_exiled_count_filter(filter)
            {
                let count_text = small_number_word(*count as u32)
                    .unwrap_or_else(|| count.to_string());
                return format!("{count_text} or more cards have been exiled with {this_perm}", this_perm = ironsmith_core::filter_model::this_perm());
            }
            // Upper bounds on a counted set read as "fewer": "if you control
            // four or fewer lands", "if there are fewer than six creature
            // cards in your graveyard".
            if let (Value::Count(filter), operator, Value::Fixed(count)) =
                (left.unhinted(), operator, right.unhinted())
                && matches!(
                    operator,
                    crate::effect::ValueComparisonOperator::LessThan
                        | crate::effect::ValueComparisonOperator::LessThanOrEqual
                )
                && *count > 0
            {
                let count_text =
                    small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
                let bound = |objects: &str| {
                    if matches!(operator, crate::effect::ValueComparisonOperator::LessThan) {
                        format!("fewer than {count_text} {objects}")
                    } else {
                        format!("{count_text} or fewer {objects}")
                    }
                };
                if filter.zone == Some(Zone::Graveyard) {
                    let subject = describe_count_filter_value_subject(filter);
                    return format!("there are {}", bound(&subject));
                }
                if filter.zone == Some(Zone::Battlefield)
                    && filter.controller == Some(PlayerFilter::You)
                {
                    let mut base = filter.clone();
                    base.controller = None;
                    base.zone = None;
                    let objects = pluralize_relative_object_phrase(strip_indefinite_article(
                        &base.description(),
                    ));
                    return format!("you control {}", bound(&objects));
                }
            }
            if let (
                Value::Count(filter),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(count),
            ) = (left, operator, right)
                && filter.zone == Some(Zone::Graveyard)
            {
                let count_text = small_number_word(*count as u32)
                    .unwrap_or_else(|| count.to_string());
                let subject = describe_count_filter_value_subject(filter);
                return format!("there are {} or more {}", count_text, subject);
            }
            if let (
                Value::Count(filter),
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(count),
            ) = (left, operator, right)
                && filter.zone == Some(Zone::Battlefield)
            {
                let count_text = small_number_word(*count as u32)
                    .unwrap_or_else(|| count.to_string());
                // "If a black creature with flying is attacking" (Slingbow
                // Trap): one attacking object is an attacking existential.
                if ironsmith_core::semantic_audit::semantic_audit_active()
                    && *count == 1
                    && filter.attacking
                    && filter.with_counter.is_none()
                {
                    let mut subject_filter = filter.clone();
                    subject_filter.attacking = false;
                    subject_filter.zone = None;
                    let subject =
                        subject_filter.describe().without_article().to_string();
                    return format!("{} is attacking", with_indefinite_article(&subject));
                }
                if let Some(counter) = filter.with_counter {
                    let mut subject_filter = filter.clone();
                    subject_filter.with_counter = None;
                    subject_filter.zone = None;
                    let subject =
                        subject_filter.describe().without_article().to_string();
                    let noun = pluralize_relative_object_phrase(&subject);
                    return format!(
                        "{count_text} or more {noun} have {} on them",
                        describe_counter_constraint_phrase(counter)
                    );
                }
                let subject = filter.describe().without_article().to_string();
                let noun = pluralize_relative_object_phrase(&subject);
                // "if three or more creatures are attacking" (Lethargy Trap).
                if filter.attacking {
                    let mut attackers = filter.clone();
                    attackers.attacking = false;
                    let head = pluralize_relative_object_phrase(
                        attackers.describe().without_article(),
                    );
                    if !head.contains(' ') && !head.is_empty() {
                        return format!("{count_text} or more {head} are attacking");
                    }
                }
                // "if you control two or more Vampires": a count of your own
                // battlefield permanents reads with you as the subject.
                if filter.controller == Some(PlayerFilter::You) {
                    let mut owned = filter.clone();
                    owned.controller = None;
                    let owned =
                        pluralize_relative_object_phrase(owned.describe().without_article());
                    return format!("you control {count_text} or more {owned}");
                }
                return format!("there are {} or more {} on the battlefield", count_text, noun);
            }
            if let (
                Value::Count(filter),
                crate::effect::ValueComparisonOperator::GreaterThan,
                Value::Fixed(0),
            ) = (left, operator, right)
                && filter.zone == Some(Zone::Battlefield)
            {
                let mut described_filter = filter.clone();
                described_filter.zone = None;
                if let Some(name) = described_filter.name.as_mut() {
                    *name = title_case_card_name_fragment(name);
                }
                let object_text = described_filter.description();
                let object_text = with_indefinite_article(&object_text);
                return format!("{object_text} is on the battlefield");
            }
            if let (
                Value::Count(controlled),
                crate::effect::ValueComparisonOperator::LessThan,
                Value::Count(yours),
            ) = (left.unhinted(), operator, right.unhinted())
                && controlled.controller == Some(PlayerFilter::IteratedPlayer)
                && yours.controller == Some(PlayerFilter::You)
            {
                let mut controlled_base = controlled.clone();
                controlled_base.controller = None;
                let mut your_base = yours.clone();
                your_base.controller = None;
                if controlled_base == your_base {
                    let objects = pluralize_relative_object_phrase(strip_indefinite_article(
                        &controlled_base.description(),
                    ));
                    return format!("that player controls fewer {objects} than you");
                }
            }
            if let (
                Value::Count(controlled),
                crate::effect::ValueComparisonOperator::LessThan,
                Value::GreatestCount(most),
            ) = (left.unhinted(), operator, right.unhinted())
                && controlled.controller == Some(PlayerFilter::IteratedPlayer)
                && most.controller == Some(PlayerFilter::Any)
            {
                let mut controlled_base = controlled.clone();
                controlled_base.controller = None;
                let mut most_base = most.clone();
                most_base.controller = None;
                if controlled_base == most_base {
                    let objects = pluralize_relative_object_phrase(strip_indefinite_article(
                        &controlled_base.description(),
                    ));
                    return format!(
                        "that player controls fewer {objects} than the player who controls the most {objects}"
                    );
                }
            }
            if let (Value::Count(filter), operator, Value::Fixed(count)) =
                (left.unhinted(), operator, right.unhinted())
                && filter.controller == Some(PlayerFilter::IteratedPlayer)
                && matches!(
                    operator,
                    crate::effect::ValueComparisonOperator::GreaterThanOrEqual
                        | crate::effect::ValueComparisonOperator::LessThanOrEqual
                )
                && *count >= 0
            {
                let mut base = filter.clone();
                base.controller = None;
                let objects = pluralize_relative_object_phrase(strip_indefinite_article(
                    &base.description(),
                ));
                let count =
                    small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
                let comparison = if matches!(
                    operator,
                    crate::effect::ValueComparisonOperator::GreaterThanOrEqual
                ) {
                    "more"
                } else {
                    "fewer"
                };
                return condition_clause(
                    ConditionSubject::ThatPlayer,
                    ConditionVerb::Controls,
                    &format!("{count} or {comparison} {objects}"),
                );
            }
            if let (
                Value::SpellsCastThisTurnMatching {
                    player,
                    filter,
                    exclude_source,
                },
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(1),
            ) = (left, operator, right)
            {
                let object = describe_spell_cast_condition_object(filter);
                let object = if *exclude_source {
                    format!("another {}", strip_indefinite_article(&object))
                } else {
                    object
                };
                if *player == PlayerFilter::You {
                    return format!(
                        "you've cast {} this turn",
                        object
                    );
                }
                // "if an opponent cast a blue spell this turn" (Ricochet Trap).
                if *player == PlayerFilter::Opponent {
                    return format!("an opponent cast {object} this turn");
                }
                let subject = describe_player_filter(player);
                return format!(
                    "{} {} cast {} this turn",
                    subject,
                    player_verb(&subject, "have", "has"),
                    object
                );
            }
            if let (
                Value::SpellsCastThisTurnMatching {
                    player,
                    filter,
                    exclude_source: false,
                },
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                Value::Fixed(count),
            ) = (left, operator, right)
                && *count >= 2
            {
                let object = describe_spell_cast_condition_object(filter);
                let objects = pluralize_relative_object_phrase(strip_indefinite_article(&object));
                let count_text =
                    small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
                if *player == PlayerFilter::You {
                    return format!("you've cast {count_text} or more {objects} this turn");
                }
                if *player == PlayerFilter::Opponent {
                    return format!("an opponent cast {count_text} or more {objects} this turn");
                }
                let subject = describe_player_filter(player);
                return format!(
                    "{} {} cast {count_text} or more {objects} this turn",
                    subject,
                    player_verb(&subject, "have", "has"),
                );
            }
            if matches!(operator, crate::effect::ValueComparisonOperator::Equal)
                && right.has_surface_hint(ValueSurfaceHint::ExactComparison)
            {
                return format!(
                    "{} is exactly {}",
                    describe_value(left),
                    describe_value(right)
                );
            }
            // "if it has dealt 10 or more damage to that player this turn"
            // (Vessel of the All-Consuming): one referenced source's damage
            // total to a player this turn.
            if *operator == crate::effect::ValueComparisonOperator::GreaterThanOrEqual
                && let Value::Fixed(count) = right.unhinted()
                && *count >= 2
                && let Value::DamageHistory(query) = left.unhinted()
                && query.reduction == ironsmith_core::DamageHistoryReduction::Total
                && let ironsmith_core::DamageHistorySources::Reference(source) = &query.sources
                && let ironsmith_core::DamageHistoryRecipients::Players(player) = &query.recipients
            {
                let damage = match query.combat {
                    Some(true) => "combat damage",
                    Some(false) => "noncombat damage",
                    None => "damage",
                };
                let source = describe_choose_spec(source);
                return format!(
                    "{source} has dealt {count} or more {damage} to {} this turn",
                    describe_player_filter(player)
                );
            }
            // "if a source you controlled dealt 5 or more damage this turn"
            // (Dragon Cultist): the largest one-source total this turn.
            if *operator == crate::effect::ValueComparisonOperator::GreaterThanOrEqual
                && let Value::Fixed(count) = right.unhinted()
                && *count >= 1
                && let Value::DamageHistory(query) = left.unhinted()
                && query.reduction == ironsmith_core::DamageHistoryReduction::LargestSourceTotal
                && query.combat.is_none()
                && matches!(query.recipients, ironsmith_core::DamageHistoryRecipients::Any)
                && let ironsmith_core::DamageHistorySources::Matching(filter) = &query.sources
            {
                // An untyped source filter names any source, by who
                // controlled it.
                let mut untyped = filter.clone();
                let controller = untyped.controller.take();
                if untyped.zone == Some(Zone::Battlefield) {
                    untyped.zone = None;
                }
                let source = if untyped == ObjectFilter::default() {
                    match controller {
                        None => Some("a source".to_string()),
                        Some(PlayerFilter::You) => Some("a source you controlled".to_string()),
                        Some(PlayerFilter::Opponent) => {
                            Some("a source an opponent controlled".to_string())
                        }
                        _ => None,
                    }
                } else {
                    None
                };
                if let Some(source) = source {
                    return format!("{source} dealt {count} or more damage this turn");
                }
            }
            // "If those creatures have total power 8 or greater" (Ultra
            // Magnus): the aggregate ranges over a set tagged by an earlier
            // effect of the same ability, so it reads as a back-reference.
            if *operator == crate::effect::ValueComparisonOperator::GreaterThanOrEqual
                && let Value::Fixed(count) = right.unhinted()
                && let Some((characteristic, filter)) = match left.unhinted() {
                    Value::TotalPower(filter) => Some(("power", filter)),
                    Value::TotalToughness(filter) => Some(("toughness", filter)),
                    _ => None,
                }
                && let [constraint] = filter.tagged_constraints.as_slice()
                && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                && constraint.tag.as_str() != ironsmith_core::ATTACKING_GROUP_TAG
                && constraint.tag.as_str() != "triggering"
                && filter.controller.is_none()
            {
                let mut base = filter.clone();
                base.tagged_constraints.clear();
                base.zone = None;
                let objects = pluralize_relative_object_phrase(strip_indefinite_article(
                    &base.description(),
                ));
                return format!(
                    "those {objects} have total {characteristic} {count} or greater"
                );
            }
            // "If creatures you control have total toughness 10 or greater".
            if *operator == crate::effect::ValueComparisonOperator::GreaterThanOrEqual
                && let Value::Fixed(count) = right.unhinted()
                && let Some((characteristic, filter)) = match left.unhinted() {
                    Value::TotalPower(filter) => Some(("power", filter)),
                    Value::TotalToughness(filter) => Some(("toughness", filter)),
                    _ => None,
                }
                && filter.controller == Some(PlayerFilter::You)
            {
                let mut base = filter.clone();
                base.controller = None;
                base.zone = None;
                let objects = pluralize_relative_object_phrase(strip_indefinite_article(
                    &base.description(),
                ));
                return format!(
                    "{objects} you control have total {characteristic} {count} or greater"
                );
            }
            // "If exactly one creature is attacking" (Pitfall Trap): an exact
            // count of one attacker reads as the attack itself.
            if *operator == crate::effect::ValueComparisonOperator::Equal
                && let Value::Fixed(1) = right.unhinted()
                && let Value::Count(filter) = left.unhinted()
                && filter.attacking
            {
                let mut attacker = filter.clone();
                attacker.attacking = false;
                return format!("exactly one {} is attacking", attacker.quantified_description());
            }
            // Counted thresholds read as existence: "if there are two or more
            // counters among creatures you control", "if you control two or
            // more nontoken permanents with the same name as one another".
            if *operator == crate::effect::ValueComparisonOperator::GreaterThanOrEqual
                && let Value::Fixed(count) = right.unhinted()
                && *count >= 2
            {
                let count_text =
                    small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
                if left.has_surface_hint(ValueSurfaceHint::CountersAmong)
                    && let Value::CountersOn(spec, counter_type) = left.unhinted()
                    && let ChooseSpec::All(filter) = spec.unhinted()
                {
                    let subject = pluralize_noun_phrase(&filter.description());
                    let counters = match counter_type {
                        Some(counter_type) => format!("{} counters", counter_type.description()),
                        None => "counters".to_string(),
                    };
                    return format!("there are {count_text} or more {counters} among {subject}");
                }
                if let Value::DamageHistory(query) = left.unhinted()
                    && query.reduction == ironsmith_core::DamageHistoryReduction::DistinctSources
                    && query.recipients == ironsmith_core::DamageHistoryRecipients::Any
                    && let ironsmith_core::DamageHistorySources::Matching(filter) = &query.sources
                    && *filter == ObjectFilter::default().you_control()
                {
                    let damage = match query.combat {
                        Some(true) => "combat damage",
                        Some(false) => "noncombat damage",
                        None => "damage",
                    };
                    return format!(
                        "{count_text} or more sources you controlled dealt {damage} this turn"
                    );
                }
                if let Value::GreatestSharedNameCount(filter) = left.unhinted()
                    && filter.controller == Some(PlayerFilter::You)
                {
                    let mut base = filter.clone();
                    base.controller = None;
                    base.zone = None;
                    let objects = pluralize_relative_object_phrase(strip_indefinite_article(
                        &base.description(),
                    ));
                    return format!(
                        "you control {count_text} or more {objects} with the same name as one another"
                    );
                }
            }
            // Counted thresholds over card types and zone-move results read as
            // existence/agency: "if there were three or more card types among
            // the sacrificed permanents", "if you return four or more nontoken
            // permanents you control this way", "if a graveyard has twenty or
            // more cards in it".
            if *operator == crate::effect::ValueComparisonOperator::GreaterThanOrEqual
                && let Value::Fixed(count) = right.unhinted()
                && *count >= 1
            {
                let count_text =
                    small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
                if *count >= 2
                    && let Value::CardTypesAmong(filter) = left.unhinted()
                {
                    // "cards exiled with this creature" is a standing link
                    // (Keen-Eyed Curator); only a one-shot result is past.
                    let tense = if count_filter_names_sacrificed_objects(filter) {
                        "were"
                    } else {
                        "are"
                    };
                    return format!(
                        "there {tense} {count_text} or more card types among {}",
                        describe_count_filter_value_subject(filter)
                    );
                }
                if *count >= 2
                    && let Value::PriorEffectMetric { query, .. }
                    | Value::PendingPriorEffectMetric(query) = left.unhinted()
                    && matches!(
                        query.metric,
                        crate::effect::EffectMetric::Count
                            | crate::effect::EffectMetric::ChosenCount
                            | crate::effect::EffectMetric::AffectedCount
                    )
                    && let Ok(basis) = prior_effect_acted_basis(query, true)
                    && basis.action == crate::effect::PriorEffectAction::Returned
                {
                    let objects = basis.noun;
                    if query
                        .filter
                        .as_ref()
                        .is_some_and(|filter| filter.controller == Some(PlayerFilter::You))
                    {
                        return format!("you return {count_text} or more {objects} this way");
                    }
                    return format!("{count_text} or more {objects} were returned this way");
                }
                // "If you have seven or more land cards in your hand"
                // (Sasaya, Orochi Ascendant).
                if *count >= 2
                    && let Value::Count(filter) = left.unhinted()
                    && filter.zone == Some(Zone::Hand)
                    && filter.owner == Some(PlayerFilter::You)
                {
                    let mut cards = filter.clone();
                    cards.zone = None;
                    cards.owner = None;
                    cards.set_explicit_card_noun(true);
                    return format!(
                        "you have {count_text} or more {} in your hand",
                        describe_count_filter_value_subject(&cards)
                    );
                }
                if *count == 1
                    && let Value::CountPlayersWithCardsInGraveyardAtLeast(
                        PlayerFilter::Any,
                        minimum,
                    ) = left.unhinted()
                {
                    let minimum = ironsmith_core::cardinal_word(*minimum)
                        .unwrap_or_else(|| minimum.to_string());
                    return format!("a graveyard has {minimum} or more cards in it");
                }
            }
            // A literal bound reads as "N or less"/"N or greater" in oracle
            // regardless of what quantity is being compared.
            if let Value::Fixed(count) = right.unhinted() {
                // "If you put fewer than two lands onto the battlefield this
                // way" (Expand the Sphere).
                let (_, counted_objects) = describe_value_counted_objects(left);
                if *operator == crate::effect::ValueComparisonOperator::LessThan
                    && *count >= 2
                    && let Value::PriorEffectMetric { query, .. }
                    | Value::PendingPriorEffectMetric(query) = left.unhinted()
                    && matches!(
                        query.metric,
                        crate::effect::EffectMetric::Count
                            | crate::effect::EffectMetric::ChosenCount
                            | crate::effect::EffectMetric::AffectedCount
                    )
                    && let Ok(basis) = prior_effect_acted_basis(query, true)
                    && basis.action == crate::effect::PriorEffectAction::PutOntoBattlefield
                    && let objects = basis.noun.as_str()
                    && !objects.contains(' ')
                {
                    let count_text =
                        small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
                    return format!(
                        "you put fewer than {count_text} {objects} onto the battlefield this way"
                    );
                }
                // "If a creature card was discarded this way" (Lukka, Wayward
                // Bonder), "If a Goblin was sacrificed this way": a count of
                // at least one matching object acted on by an earlier step.
                if *operator == crate::effect::ValueComparisonOperator::GreaterThanOrEqual
                    && *count == 1
                    && let Value::PriorEffectMetric { query, .. }
                    | Value::PendingPriorEffectMetric(query) = left.unhinted()
                    && query.metric == crate::effect::EffectMetric::Count
                    && query.filter.is_some()
                    && matches!(query.player, None | Some(PlayerFilter::You))
                    && let Some(action) = query.action.filter(|action| {
                        matches!(
                            action,
                            crate::effect::PriorEffectAction::Sacrificed
                                | crate::effect::PriorEffectAction::Discarded
                        )
                    })
                {
                    let noun = prior_effect_query_noun(query, false);
                    let action = describe_prior_effect_action_clause(action);
                    return format!("{} was {action} this way", with_indefinite_article(&noun));
                }
                // "if Spiny Starfish regenerated this turn": regenerating at
                // least once is the regeneration itself.
                if *operator == crate::effect::ValueComparisonOperator::GreaterThanOrEqual
                    && *count == 1
                    && matches!(left.unhinted(), Value::SourceRegeneratedThisTurnCount)
                {
                    return format!(
                        "{} regenerated this turn",
                        ironsmith_core::filter_model::this_perm()
                    );
                }
                match operator {
                    crate::effect::ValueComparisonOperator::GreaterThanOrEqual => {
                        // "if there are four or more creature cards exiled
                        // with this artifact" (Negative Zone Portal).
                        if *count >= 2
                            && let Some(objects) = counted_objects.as_deref()
                            && let Value::Count(filter) = left.unhinted()
                            && filter.tagged_constraints.iter().any(|constraint| {
                                constraint.relation
                                    == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                                    && constraint.tag.as_str() == crate::tag::SOURCE_EXILED_TAG
                            })
                        {
                            let count_text = small_number_word(*count as u32)
                                .unwrap_or_else(|| count.to_string());
                            return format!("there are {count_text} or more {objects}");
                        }
                        return format!("{} is {count} or greater", describe_value(left));
                    }
                    crate::effect::ValueComparisonOperator::LessThanOrEqual => {
                        // "if there are no cards exiled with this enchantment"
                        // (Search the City): a count bounded by zero is absence.
                        if *count == 0
                            && let Some(objects) = counted_objects.as_deref()
                        {
                            return format!("there are no {objects}");
                        }
                        return format!("{} is {count} or less", describe_value(left));
                    }
                    _ => {}
                }
            }
            // "a player has no cards in hand" (Lupine Prototype): fewer
            // players hold a card than there are players.
            if *operator == crate::effect::ValueComparisonOperator::LessThan
                && let Value::CountPlayersWithCardsInHandAtLeast(PlayerFilter::Any, 1) = left.unhinted()
                && let Value::CountPlayers(PlayerFilter::Any) = right.unhinted()
            {
                return "a player has no cards in hand".to_string();
            }
            // "If X is 2, ..." (Multiple Choice): an exact announced-X
            // threshold reads as a plain copula.
            if *operator == crate::effect::ValueComparisonOperator::Equal
                && let Value::Fixed(count) = right.unhinted()
                && describe_value(left) == "X"
            {
                return format!("X is {count}");
            }
            let operator_text = match operator {
                crate::effect::ValueComparisonOperator::GreaterThan => "is greater than",
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual => {
                    "is greater than or equal to"
                }
                crate::effect::ValueComparisonOperator::Equal => "is equal to",
                crate::effect::ValueComparisonOperator::LessThan => "is less than",
                crate::effect::ValueComparisonOperator::LessThanOrEqual => {
                    "is less than or equal to"
                }
                crate::effect::ValueComparisonOperator::NotEqual => "is not equal to",
            };
            format!(
                "{} {} {}",
                describe_value(left),
                operator_text,
                describe_value(right)
            )
        }
        Condition::OwnsCardExiledWithCounter(counter) => format!(
            "you own a card in exile with a {} counter on it",
            counter.description()
        ),
        Condition::SourceAttackedThisTurn => "this creature attacked this turn".to_string(),
        Condition::SourceAttackedBattleThisTurn => {
            "it attacked a battle this turn".to_string()
        }
        Condition::SourceSuspected => condition_clause(ConditionSubject::Source("this creature".to_string()), ConditionVerb::Is, "suspected"),
        Condition::SourceDealtCombatDamageToPlayerThisTurn => {
            "it dealt combat damage to a player this turn".to_string()
        }
        Condition::PlayerWasDealtCombatDamageByCreatureSubtypeThisTurn { player, subtype } => {
            let player_text = match player {
                PlayerFilter::Any => "a player".to_string(),
                PlayerFilter::Opponent => "an opponent".to_string(),
                _ => describe_player_filter(player),
            };
            format!(
                "{player_text} was dealt combat damage by a {subtype} this turn"
            )
        }
        Condition::SourceCameUnderYourControlThisTurn => {
            "this creature came under your control this turn".to_string()
        }
        Condition::SourceCameUnderYourControlSinceYourLastUpkeep => {
            format!("{this_perm} came under your control since the beginning of your last upkeep", this_perm = ironsmith_core::filter_model::this_perm())
                .to_string()
        }
        Condition::SourceAttackedOrBlockedThisCombat => {
            "this creature attacked or blocked this combat".to_string()
        }
        Condition::SourceAttackedThisCombat => "this creature attacked this combat".to_string(),
        Condition::SourceAttackedOrBlockedThisTurn => {
            "this creature attacked or blocked this turn".to_string()
        }
        Condition::SourceChosenOption(option) => {
            format!("the chosen option is {}", option)
        }
        Condition::SourceIsUntapped => condition_clause(ConditionSubject::Source(ironsmith_core::filter_model::this_src().to_string()), ConditionVerb::Is, "untapped"),
        Condition::SourceIsAttacking => condition_clause(ConditionSubject::Source(ironsmith_core::filter_model::this_src().to_string()), ConditionVerb::Is, "attacking"),
        Condition::SourceIsBlocking => condition_clause(ConditionSubject::Source(ironsmith_core::filter_model::this_src().to_string()), ConditionVerb::Is, "blocking"),
        Condition::SourceIsSoulbondPaired => {
            condition_clause(ConditionSubject::Source("this creature".to_string()), ConditionVerb::Is, "paired with another creature")
        }
        Condition::SourceSoulbondPartnerMatches(filter) => condition_clause(
            ConditionSubject::Source("this creature".to_string()),
            ConditionVerb::Is,
            &format!("paired with {}", filter.description()),
        ),
        Condition::TurnHistory(condition) => describe_turn_history_condition(condition),
        Condition::PlayerGraveyardHasCardsAtLeast { player, count } => {
            format!("{player:?}'s graveyard has {count} or more cards")
        }
        Condition::XValueAtLeast(min) => format!("X is {min} or more"),
        Condition::AllTargetsStillLegal => {
            "both targets are still legal as this ability resolves".to_string()
        }
        Condition::Custom(id) => match id.as_str() {
            "you_would_proliferate" => "you would proliferate".to_string(),
            "opponent_would_proliferate" => "an opponent would proliferate".to_string(),
            "player_would_proliferate" => "a player would proliferate".to_string(),
            "opponent_would_begin_extra_turn" => {
                "an opponent would begin an extra turn".to_string()
            }
            "player_would_begin_extra_turn" => "a player would begin an extra turn".to_string(),
            _ => format!("custom condition {id}"),
        },
        Condition::Not(inner) => {
            if let Condition::XValueAtLeast(minimum) = inner.as_ref()
                && *minimum >= 1
            {
                // "If X is 2 or less" (Slumbering Trudge).
                format!("X is {} or less", minimum - 1)
            } else if let Condition::PlayerIsMonarch { player } = inner.as_ref()
                && *player != PlayerFilter::Any
            {
                // "If you're not the monarch" (Court of Vantress).
                let subject = describe_player_filter(player);
                if subject == "you" {
                    "you're not the monarch".to_string()
                } else {
                    format!("{subject} isn't the monarch")
                }
            } else if let Condition::ValueComparison {
                left,
                operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                right,
            } = inner.as_ref()
                && let Value::LifeLostThisTurn(player) = left.unhinted()
                && matches!(right.unhinted(), Value::Fixed(count) if *count <= 1)
            {
                // "if you didn't lose life this turn" (Luminarch Ascension).
                let subject = describe_player_filter(player);
                let subject = if matches!(player, PlayerFilter::Target(_)) {
                    "they".to_string()
                } else {
                    subject
                };
                format!("{subject} didn't lose life this turn")
            } else if let Condition::TurnHistory(
                ironsmith_core::TurnHistoryCondition::ActivePlayerAttackedControllerThisTurn,
            ) = inner.as_ref()
            {
                // "if they didn't attack you that turn" (Faramir, Prince of
                // Ithilien).
                "they didn't attack you that turn".to_string()
            } else if let Condition::TriggeringObjectTappedForAttack = inner.as_ref() {
                // "if it isn't being declared as an attacker" (Verity Circle).
                "it isn't being declared as an attacker".to_string()
            } else if let Condition::Or(left, right) = inner.as_ref()
                && let (Condition::TargetMatches(first), Condition::TargetMatches(second)) =
                    (left.as_ref(), right.as_ref())
                && *first == {
                    let mut attacking = ObjectFilter::default();
                    attacking.attacking = true;
                    attacking
                }
                && *second == {
                    let mut blocking = ObjectFilter::default();
                    blocking.blocking = true;
                    blocking
                }
            {
                // "Each other creature you control gets +3/+3 as long as it's
                // not attacking or blocking" (The Muckslinger Gang).
                "it's not attacking or blocking".to_string()
            } else if matches!(
                inner.as_ref(),
                Condition::TargetObjectsHaveDifferentColorSets
            ) {
                "the target objects have the same color set".to_string()
            } else if let Condition::PlayerControls {
                player: PlayerFilter::Any,
                filter,
            } = inner.as_ref()
                && filter.attacking
                && filter.attacking_player_only
                && filter.attacking_player_or_planeswalker_controlled_by == Some(PlayerFilter::You)
                && filter.controller.is_none()
                && filter.subtypes.is_empty()
                && filter.card_types == [CardType::Creature]
            {
                // "if none of those creatures attacked you" (Firemane
                // Commando): no player controls a creature attacking you.
                "no creatures are attacking you".to_string()
            } else if let Condition::TurnHistory(
                ironsmith_core::TurnHistoryCondition::PlayerHasBegunExtraTurnThisGame(player),
            ) = inner.as_ref()
            {
                // "if you haven't begun an extra turn this game" (H.M.S.
                // Bounty).
                if *player == PlayerFilter::You {
                    "you haven't begun an extra turn this game".to_string()
                } else {
                    format!(
                        "{} hasn't begun an extra turn this game",
                        describe_player_filter(player)
                    )
                }
            } else if let Condition::TurnHistory(
                ironsmith_core::TurnHistoryCondition::PlayerWasDealtCombatDamageSinceTheirLastTurn(
                    player,
                ),
            ) = inner.as_ref()
            {
                // "if you haven't been dealt combat damage since your last
                // turn" (Marchesa, Resolute Monarch).
                if *player == PlayerFilter::You {
                    "you haven't been dealt combat damage since your last turn".to_string()
                } else {
                    format!(
                        "{} hasn't been dealt combat damage since their last turn",
                        describe_player_filter(player)
                    )
                }
            } else if matches!(
                inner.as_ref(),
                Condition::TargetMatches(_) | Condition::TaggedObjectMatches(..)
            ) && describe_condition(inner) == "it attacked this turn"
            {
                // "destroy it ... if it didn't attack this turn" (Nettling
                // Imp, Arcum's Whistle).
                "it didn't attack this turn".to_string()
            } else if let Some(compact) =
                describe_negated_tagged_object_identity_disjunction(inner)
            {
                compact
            } else if let Condition::PlayerCastSpellsThisTurnOrMore { player, count } =
                inner.as_ref()
            {
                let subject = describe_player_filter(player);
                if *count <= 1 {
                    format!(
                        "{} {} cast a spell this turn",
                        subject,
                        player_verb(&subject, "haven't", "hasn't")
                    )
                } else {
                    let count_text =
                        small_number_word(*count).unwrap_or_else(|| count.to_string());
                    format!(
                        "{} {} cast fewer than {count_text} spells this turn",
                        subject,
                        player_verb(&subject, "have", "has")
                    )
                }
            } else if let Condition::PlayerCompletedDungeon {
                player,
                dungeon_name,
            } = inner.as_ref()
            {
                let subject = describe_player_filter(player);
                match dungeon_name {
                    Some(name) => format!(
                        "{} {} completed {}",
                        subject,
                        player_verb(&subject, "haven't", "hasn't"),
                        title_case_card_name_fragment(name)
                    ),
                    None => format!(
                        "{} {} completed a dungeon",
                        subject,
                        player_verb(&subject, "haven't", "hasn't")
                    ),
                }
            } else if let Condition::TriggeringObjectHadCounters {
                counter_type,
                min_count,
            } = inner.as_ref()
            {
                if *min_count == 1 {
                    format!(
                        "the triggering object had no {} counters",
                        counter_type.description()
                    )
                } else {
                    format!(
                        "the triggering object had fewer than {min_count} {} counters",
                        counter_type.description()
                    )
                }
            } else if let Condition::SourceWasCast = inner.as_ref() {
                // "if it wasn't cast" (Freestrider Commando).
                "it wasn't cast".to_string()
            } else if let Condition::SourceIsSaddled = inner.as_ref() {
                "this creature isn't saddled".to_string()
            } else if let Condition::ManaSpentToCastThisSpellAtLeast { amount, symbol } =
                inner.as_ref()
            {
                let amount_text = small_number_word(*amount).unwrap_or_else(|| amount.to_string());
                match symbol {
                    // "if {C} wasn't spent to cast it" (Wumpus Aberration).
                    Some(symbol) if *amount == 1 => format!(
                        "{} wasn't spent to cast it",
                        describe_mana_symbol(*symbol)
                    ),
                    Some(symbol) => format!(
                        "fewer than {amount_text} {} mana was spent to cast this spell",
                        describe_mana_symbol(*symbol)
                    ),
                    // "no mana was spent to cast it" (Freestrider Commando).
                    None if *amount == 1 => "no mana was spent to cast this spell".to_string(),
                    None => format!(
                        "fewer than {amount_text} mana was spent to cast this spell"
                    ),
                }
            } else if let Condition::ValueComparison {
                left: left @ Value::Count(_),
                operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                right: Value::Fixed(count),
            } = inner.as_ref()
            {
                let count_text = number_word(*count).unwrap_or_else(|| count.to_string());
                format!("{} is less than {count_text}", describe_value(left))
            } else if let Condition::TargetSpellManaSpentToCastAtLeast {
                amount: 1,
                symbol: None,
            } = inner.as_ref()
            {
                "no mana was spent to cast the target spell".to_string()
            } else if let Condition::TriggeringSpellManaSpentToCastAtLeast {
                amount: 1,
                symbol: None,
            } = inner.as_ref()
            {
                "no mana was spent to cast it".to_string()
            } else if let Condition::ColoredManaSpentToCastThisSpellAtLeast(1) = inner.as_ref() {
                "no colored mana was spent to cast this spell".to_string()
            } else if let Condition::TriggeringSpellColoredManaSpentToCastAtLeast(1) =
                inner.as_ref()
            {
                "no colored mana was spent to cast it".to_string()
            } else if let Condition::SourceIsTapped = inner.as_ref() {
                condition_clause(ConditionSubject::Source(ironsmith_core::filter_model::this_src().to_string()), ConditionVerb::Is, "untapped")
            } else if let Condition::SourceIsRenowned = inner.as_ref() {
                "this creature isn't renowned".to_string()
            } else if let Condition::YourTurn = inner.as_ref() {
                "it is not your turn".to_string()
            } else if let Condition::TurnHistory(
                ironsmith_core::TurnHistoryCondition::TriggeringObjectWasCast,
            ) = inner.as_ref()
            {
                "it wasn't cast".to_string()
            } else if let Condition::TurnHistory(
                ironsmith_core::TurnHistoryCondition::TriggeringAbilityIsManaAbility,
            ) = inner.as_ref()
            {
                "it isn't a mana ability".to_string()
            } else if let Condition::TurnHistory(
                ironsmith_core::TurnHistoryCondition::TriggeringObjectWasCastFromZone(
                    Zone::Hand,
                ),
            ) = inner.as_ref()
            {
                "it wasn't cast from your hand".to_string()
            } else if let Condition::TurnHistory(
                ironsmith_core::TurnHistoryCondition::PlayerPlayedLandThisTurn(
                    PlayerFilter::You,
                ),
            ) = inner.as_ref()
            {
                "you didn't play a land this turn".to_string()
            } else if let Condition::TurnHistory(
                ironsmith_core::TurnHistoryCondition::PlayerActivatedLoyaltyAbilityThisTurn(
                    PlayerFilter::You,
                ),
            ) = inner.as_ref()
            {
                "you didn't activate a loyalty ability of a planeswalker this turn".to_string()
            } else if let Condition::TurnHistory(
                ironsmith_core::TurnHistoryCondition::TriggeringObjectDied,
            ) = inner.as_ref()
            {
                "it didn't die".to_string()
            } else if let Condition::TurnHistory(
                ironsmith_core::TurnHistoryCondition::PlayerPlayedCardFromZoneThisTurn {
                    player: PlayerFilter::You,
                    zone: Zone::Exile,
                },
            ) = inner.as_ref()
            {
                "you didn't play a card from exile this turn".to_string()
            } else if let Condition::TurnHistory(
                ironsmith_core::TurnHistoryCondition::TriggeringPlayersTurn {
                    definite_player,
                },
            ) = inner.as_ref()
            {
                if *definite_player {
                    "it's not that player's turn".to_string()
                } else {
                    "it's not their turn".to_string()
                }
            } else if let Condition::ValueComparison {
                left,
                operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                right,
            } = inner.as_ref()
                && matches!(right.unhinted(), Value::Fixed(1))
                && let Value::PriorEffectMetric { query, .. } = left.unhinted()
                && query.source == crate::effect::EffectMetricSource::AffectedObjects
                && query.metric == crate::effect::EffectMetric::Count
                && query.player == Some(PlayerFilter::You)
                && query.action == Some(crate::effect::PriorEffectAction::PutIntoHand)
            {
                // "If you put no cards into your hand this way" (Nashi).
                "you put no cards into your hand this way".to_string()
            } else if let Condition::PlayerHasCountersOrMore {
                player,
                counter_type,
                count: 1,
            } = inner.as_ref()
            {
                // "if they don't have any rad counters" (Vexing Radgull).
                let subject = describe_player_filter(player);
                format!(
                    "{subject} {} have any {} counters",
                    if subject == "you" || subject == "they" { "don't" } else { "doesn't" },
                    counter_type.description()
                )
            } else if let Condition::TurnHistory(ironsmith_core::TurnHistoryCondition::CastFromZone(origin)) = inner.as_ref() {
                describe_cast_from_zone(origin, true)
            } else if let Condition::ThisSpellWasCastFromZone(Zone::Hand) = inner.as_ref() {
                // The negation of "you cast it from your hand" keeps its
                // viewpoint (Epochrasite, Phage the Untouchable).
                "you didn't cast it from your hand".to_string()
            } else if let Condition::ThisSpellWasCastFromZone(zone) = inner.as_ref() {
                let zone_text = match zone {
                    Zone::Hand => "your hand".to_string(),
                    Zone::Graveyard => "a graveyard".to_string(),
                    Zone::Exile => "exile".to_string(),
                    _ => format!("the {}", zone.name()),
                };
                format!("this spell wasn't cast from {zone_text}")
            } else if let Condition::SourceControllersMainPhase = inner.as_ref() {
                "it isn't your main phase".to_string()
            } else if let Condition::PermanentLeftBattlefieldThisTurn = inner.as_ref() {
                "no permanents left the battlefield this turn".to_string()
            } else if let Condition::NonlandPermanentLeftBattlefieldThisTurn = inner.as_ref() {
                "no nonland permanents left the battlefield this turn".to_string()
            } else if let Condition::SpellWasWarpedThisTurn = inner.as_ref() {
                "no spells were warped this turn".to_string()
            } else if let Condition::SourceMatches(filter) = inner.as_ref() {
                let mut entered_this_turn = ObjectFilter::creature();
                entered_this_turn.entered_battlefield_this_turn = true;
                if *filter == entered_this_turn {
                    "this creature didn't enter this turn".to_string()
                } else if *filter == ObjectFilter::creature() {
                    format!("{this_perm} isn't a creature", this_perm = ironsmith_core::filter_model::this_perm()).to_string()
                } else {
                    negate_self_state_condition(inner)
                }
            } else if let Condition::ThisSpellWasKicked = inner.as_ref() {
                "this creature wasn't kicked".to_string()
            } else if let Condition::CreatureDiedThisTurn = inner.as_ref() {
                "no creatures died this turn".to_string()
            } else if let Condition::SourceHasDealtDamageSinceEntered = inner.as_ref() {
                condition_clause(
                    ConditionSubject::Source(ironsmith_core::filter_model::this_perm().to_string()),
                    ConditionVerb::HasNotDone,
                    "dealt damage yet",
                )
            } else if let Condition::PlayerIsMonarch {
                player: PlayerFilter::Any,
            } = inner.as_ref()
            {
                "there is no monarch".to_string()
            } else if let Condition::SourceAttackedThisTurn = inner.as_ref() {
                "this creature didn't attack this turn".to_string()
            } else if let Condition::AttackedThisTurn = inner.as_ref() {
                "you didn't attack with a creature this turn".to_string()
            } else if let Condition::CardsInHandOrMore(1) = inner.as_ref() {
                condition_clause(ConditionSubject::You, ConditionVerb::Have, "no cards in hand")
            } else if let Condition::ThisSpellPaidLabel(label) = inner.as_ref()
                && label.kind == crate::cost::OptionalCostKind::CollectEvidence
            {
                "evidence wasn't collected".to_string()
            } else if let Condition::ThisSpellPaidLabel(label) = inner.as_ref()
                && label.kind == crate::cost::OptionalCostKind::Tribute
            {
                "tribute wasn't paid".to_string()
            } else if let Condition::ThisSpellPaidLabel(label) = inner.as_ref()
                && label.kind == crate::cost::OptionalCostKind::Gift
            {
                "the gift wasn't promised".to_string()
            } else if matches!(
                inner.as_ref(),
                Condition::ThisSpellWasCastAtSorceryTiming
            ) {
                "you cast this spell any time a sorcery couldn't have been cast".to_string()
            } else if let Condition::ThisSpellPaidLabel(label) = inner.as_ref() {
                if label.requires_current_turn() {
                    let mut unrestricted = label.clone();
                    unrestricted.payment_window = Default::default();
                    return format!("{} this turn", describe_condition(&Condition::Not(Box::new(Condition::ThisSpellPaidLabel(unrestricted)))));
                }
                if let crate::cost::OptionalCostKind::AlternativeCast(reference) = &label.kind {
                    return match reference.surface() {
                        ironsmith_core::AlternativeCostReferenceSurface::ManaCost => format!(
                            "the {} cost wasn't paid",
                            reference.mana_cost_text().unwrap_or("alternative")
                        ),
                        ironsmith_core::AlternativeCostReferenceSurface::NamedCost => format!(
                            "this spell's {} cost wasn't paid",
                            reference.method_name().to_ascii_lowercase()
                        ),
                        ironsmith_core::AlternativeCostReferenceSurface::ThatCost => {
                            "that cost wasn't paid".to_string()
                        }
                    };
                }
                // Render the negation as a flat clause (no parentheses): the generic
                // `not (...)` fallback collides with the reminder-text paren stripping
                // in debug_safe and would silently drop the condition.
                format!(
                    "this spell's {} cost wasn't paid",
                    label.display_label().to_ascii_lowercase()
                )
            } else if let Condition::TaggedObjectMatchedLastKnown(tag, filter) = inner.as_ref() {
                match last_known_tagged_object_reading(tag, filter) {
                    LastKnownReading::Pronoun(LastKnownVerb::Was, state) => {
                        format!("it wasn't {}", state.text())
                    }
                    reading => format!("it isn't the case that {}", reading.into_text()),
                }
            } else if let Condition::TaggedObjectMatches(tag, filter) = inner.as_ref()
                && crate::cards::is_sentence_helper_tag(tag.as_str(), "revealed")
                && let [excluded] = filter.excluded_card_types.as_slice()
                && {
                    let mut rest = filter.clone();
                    rest.excluded_card_types.clear();
                    rest.zone = None;
                    rest == ObjectFilter::default()
                }
            {
                // "If all cards revealed this way are creature cards" (Game
                // Preserve): no revealed card lacks the type.
                format!(
                    "all cards revealed this way are {} cards",
                    excluded.to_string().to_ascii_lowercase()
                )
            } else if let Condition::TaggedObjectMatches(tag, _) = inner.as_ref() {
                let (positive, clause) = describe_condition_clause(inner);
                match clause {
                    // The trigger's event object is denied with "it's not"
                    // ("if it's not a token", Vaultborn Tyrant; "if it's not a
                    // Kree", Captain Marvel).
                    Some(ConditionClause {
                        subject: ConditionSubject::It,
                        verb: ConditionVerb::Is,
                        predicate,
                        shared_tail: None,
                    }) if tag.as_str() == "triggering" => format!("it's not {predicate}"),
                    Some(clause)
                        if matches!(
                            clause.verb,
                            ConditionVerb::Is | ConditionVerb::Was | ConditionVerb::Has
                        ) =>
                    {
                        clause.negated_text()
                    }
                    _ => format!("it isn't the case that {positive}"),
                }
            } else if let Condition::PlayerTaggedObjectMatches {
                player,
                tag,
                filter,
                mode,
            } = inner.as_ref()
                && *player == PlayerFilter::You
                && *mode == crate::effect::TaggedObjectMatchMode::CurrentOrLastKnown
                && crate::cards::is_sentence_helper_tag(tag.as_str(), "revealed")
                && filter.zone == Some(Zone::Hand)
            {
                "you didn't put the card into your hand".to_string()
            } else if let Condition::PlayerControls { player, filter } = inner.as_ref()
                && *player == PlayerFilter::You
                && filter.excluded_colors.count() == 1
            {
                let color = crate::color::Color::ALL
                    .into_iter()
                    .find(|color| filter.excluded_colors.contains(*color))
                    .expect("single excluded color");
                let mut described_filter = filter.clone();
                described_filter.controller = None;
                described_filter.excluded_colors = crate::color::ColorSet::new();
                let description = described_filter.description();
                let objects = pluralize_relative_object_phrase(strip_indefinite_article(
                    &description,
                ));
                format!("all {objects} you control are {}", color.name())
            } else if let Condition::PlayerControls { player, filter } = inner.as_ref()
                && *player == PlayerFilter::You
                && filter.zone == Some(Zone::Battlefield)
                && filter.card_types == [CardType::Creature]
                && filter.ability_markers == ["decayed"]
            {
                "you control no creatures with decayed".to_string()
            } else if let Condition::PlayerControls { player, filter } = inner.as_ref() {
                if let Some(text) =
                    describe_player_controls_only_implicit_tagged_object(player, filter, true)
                {
                    return text;
                }
                if let Some(text) =
                    describe_player_controls_other_than_source(player, filter, true)
                {
                    return text;
                }
                let subject = describe_player_filter(player);
                let mut described_filter = filter.clone();
                if described_filter
                    .controller
                    .as_ref()
                    .is_some_and(|controller| controller == player)
                {
                    described_filter.controller = None;
                }
                let described = described_filter.description();
                let object_text = strip_indefinite_article(&described).to_string();
                let references_tagged_object =
                    described_filter.tagged_constraints.iter().any(|constraint| {
                        matches!(
                            constraint.relation,
                            crate::filter::TaggedOpbjectRelation::IsTaggedObject
                        )
                    });
                if references_tagged_object {
                    return format!(
                        "{} {} neither {}",
                        subject,
                        player_verb(&subject, "control", "controls"),
                        object_text
                    );
                }
                format!(
                    "{} {} {}",
                    subject,
                    player_verb(&subject, "don't control", "doesn't control"),
                    with_indefinite_article(&object_text)
                )
            } else if let Condition::ValueComparison {
                left:
                    Value::SpellsCastThisTurnMatching {
                        player,
                        filter,
                        exclude_source: false,
                    },
                operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                right: Value::Fixed(1),
            } = inner.as_ref()
            {
                let object_text = describe_spell_cast_condition_object(filter);
                if *player == PlayerFilter::Any {
                    format!("no player has cast {object_text} this turn")
                } else {
                    let subject = describe_player_filter(player);
                    format!(
                        "{} {} cast {} this turn",
                        subject,
                        player_verb(&subject, "haven't", "hasn't"),
                        object_text
                    )
                }
            } else {
                // Parentheses here are internal grouping, not reminder text. The
                // semantic text pipeline removes parentheticals, so keep the
                // fallback flat rather than silently collapsing the predicate to
                // the single word "not".
                negate_self_state_condition(inner)
            }
        }
        Condition::And(left, right) => {
            if let Some(named_creatures) =
                describe_two_named_creatures_control_condition(left, right)
            {
                return named_creatures;
            }
            // "if a Pirate and a Vehicle attacked this combat" (Fearless
            // Swashbuckler): two attack-history presences sharing one scope.
            fn attacked_presence(
                condition: &Condition,
            ) -> Option<(&ObjectFilter, &PlayerFilter, bool)> {
                let Condition::ValueComparison {
                    left,
                    operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                    right,
                } = condition
                else {
                    return None;
                };
                if !matches!(right.unhinted(), Value::Fixed(1)) {
                    return None;
                }
                let Value::TurnHistoryCount(
                    ironsmith_core::TurnHistoryCount::CreaturesAttackedWith {
                        player,
                        filter,
                        this_combat,
                        attacked: None,
                    },
                ) = left.unhinted()
                else {
                    return None;
                };
                Some((filter, player, *this_combat))
            }
            if let (Some((first, PlayerFilter::Any, first_combat)), Some((second, PlayerFilter::Any, second_combat))) =
                (attacked_presence(left), attacked_presence(right))
                && first_combat == second_combat
            {
                let when = if first_combat { "this combat" } else { "this turn" };
                return format!(
                    "{} and {} attacked {when}",
                    with_indefinite_article(&describe_history_filter_subject(first, "creature")),
                    with_indefinite_article(&describe_history_filter_subject(second, "creature")),
                );
            }
            if let Some(named_list) = describe_named_list_control_condition(condition) {
                return named_list;
            }
            if let Some(subtype_list) = describe_subtype_list_control_condition(condition) {
                return subtype_list;
            }
            // "if you've done all four this turn" (Avatar Aang): a conjunction
            // of single keyword actions you performed this turn.
            fn performed_action_leaves(condition: &Condition, count: &mut u32) -> bool {
                match condition {
                    Condition::And(left, right) => {
                        performed_action_leaves(left, count)
                            && performed_action_leaves(right, count)
                    }
                    Condition::ValueComparison {
                        left,
                        operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                        right,
                    } if matches!(right.unhinted(), Value::Fixed(1))
                        && matches!(
                            left.unhinted(),
                            Value::TurnHistoryCount(
                                ironsmith_core::TurnHistoryCount::KeywordActionsPerformed {
                                    player: PlayerFilter::You,
                                    actions,
                                }
                            ) if actions.len() == 1
                        ) =>
                    {
                        *count += 1;
                        true
                    }
                    _ => false,
                }
            }
            let mut performed = 0;
            if performed_action_leaves(condition, &mut performed)
                && performed >= 3
                && let Some(word) = small_number_word(performed)
            {
                return format!("you've done all {word} this turn");
            }
            // "as long as Kosei is enchanted, equipped, and has a counter on
            // it": a conjunction of three or more states of the source.
            fn source_state_predicates(condition: &Condition, out: &mut Vec<&'static str>) -> bool {
                match condition {
                    Condition::And(left, right) => {
                        source_state_predicates(left, out) && source_state_predicates(right, out)
                    }
                    Condition::SourceIsEnchanted => {
                        out.push("enchanted");
                        true
                    }
                    Condition::SourceIsEquipped => {
                        out.push("equipped");
                        true
                    }
                    Condition::ValueComparison { left, operator, right }
                        if matches!(
                            (left.unhinted(), operator, right.unhinted()),
                            (
                                Value::CountersOn(spec, None),
                                crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                                Value::Fixed(1),
                            ) if matches!(spec.unhinted(), ChooseSpec::Source)
                        ) =>
                    {
                        out.push("has a counter on it");
                        true
                    }
                    _ => false,
                }
            }
            let mut source_states = Vec::new();
            if source_state_predicates(condition, &mut source_states)
                && source_states.len() >= 3
                && let Some((last, init)) = source_states.split_last()
            {
                let init = init
                    .iter()
                    .enumerate()
                    .map(|(index, state)| {
                        if index == 0 { format!("is {state}") } else { (*state).to_string() }
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                let last = format!("is {last}");
                return format!("{this_perm} {init}, and {last}", this_perm = ironsmith_core::filter_model::this_perm());
            }
            // "as long as it's attacking alone": the source is attacking and
            // exactly one creature is attacking.
            if matches!(left.as_ref(), Condition::SourceIsAttacking)
                && let Condition::CountComparison {
                    count: crate::static_abilities::AnthemCountExpression::MatchingFilter(counted),
                    comparison: crate::effect::Comparison::Equal(1),
                    ..
                } = right.as_ref()
                && counted.attacking
                && counted.card_types.as_slice() == [CardType::Creature]
                && counted.controller.is_none()
                && !counted.source
                && counted.tagged_constraints.is_empty()
            {
                return "it's attacking alone".to_string();
            }
            // "If it was dealt damage this turn" / "if 4 or more damage was
            // dealt to it this turn": the last-known existence guard plus a
            // damage total to that same object.
            if let Condition::TaggedObjectMatchedLastKnown(tag, _) = left.as_ref()
                && let Condition::ValueComparison { left: amount, operator, right: bound } =
                    right.as_ref()
                && let Value::Fixed(bound) = bound.unhinted()
                && let Some(minimum) = match operator {
                    crate::effect::ValueComparisonOperator::GreaterThan => Some(*bound + 1),
                    crate::effect::ValueComparisonOperator::GreaterThanOrEqual => Some(*bound),
                    _ => None,
                }
                && minimum >= 1
                && let Value::DamageHistory(query) = amount.unhinted()
                && query.sources == ironsmith_core::DamageHistorySources::Any
                && query.combat.is_none()
                && query.reduction == ironsmith_core::DamageHistoryReduction::Total
                && matches!(&query.recipients,
                    ironsmith_core::DamageHistoryRecipients::Reference(spec)
                        if matches!(spec.base(), ChooseSpec::Tagged(recipient) if recipient == tag))
                && is_implicit_reference_tag(tag.as_str())
            {
                if minimum == 1 {
                    return condition_clause(ConditionSubject::It, ConditionVerb::Was, "dealt damage this turn");
                }
                return format!("{minimum} or more damage was dealt to it this turn");
            }
            // "if equipped creature didn't deal combat damage to a creature
            // this turn" (Thirsting Axe): the attachment check only anchors
            // the damage history to the equipped host.
            if let Condition::AttachedToSourceMatches(_) = left.as_ref()
                && let Condition::ValueComparison {
                    left: Value::DamageHistory(query),
                    operator: crate::effect::ValueComparisonOperator::Equal,
                    right: Value::Fixed(0),
                } = right.as_ref()
                && matches!(
                    query.sources,
                    ironsmith_core::DamageHistorySources::SourceAttachedObject
                )
            {
                let recipient = match &query.recipients {
                    ironsmith_core::DamageHistoryRecipients::Any => Some(String::new()),
                    ironsmith_core::DamageHistoryRecipients::MatchingObjects(filter) => Some(
                        format!(" to {}", ensure_indefinite_article(&filter.description())),
                    ),
                    ironsmith_core::DamageHistoryRecipients::Players(player) => {
                        Some(format!(" to {}", describe_player_filter(player)))
                    }
                    _ => None,
                };
                if let Some(recipient) = recipient {
                    let kind = match query.combat {
                        Some(true) => "combat damage",
                        Some(false) => "noncombat damage",
                        None => "damage",
                    };
                    return format!("equipped creature didn't deal {kind}{recipient} this turn");
                }
            }
            if matches!(
                left.as_ref(),
                Condition::TurnHistory(ironsmith_core::TurnHistoryCondition::TriggeringObjectWasCast)
            ) && matches!(right.as_ref(), Condition::Not(inner)
                if matches!(
                    inner.as_ref(),
                    Condition::TurnHistory(
                        ironsmith_core::TurnHistoryCondition::TriggeringObjectWasCastFromZone(
                            Zone::Hand
                        )
                    )
                ))
            {
                return "you cast it from anywhere other than your hand".to_string();
            }
            let cast_outside_sorcery_timing = |cast: &Condition, timing: &Condition| {
                matches!(cast, Condition::SourceWasCast)
                    && matches!(timing, Condition::Not(inner)
                        if matches!(inner.as_ref(), Condition::ThisSpellWasCastAtSorceryTiming))
            };
            if cast_outside_sorcery_timing(left, right)
                || cast_outside_sorcery_timing(right, left)
            {
                return "you cast this spell any time a sorcery couldn't have been cast".to_string();
            }
            if let Some(owned_and_controlled) =
                describe_shared_player_owned_and_controlled_condition(left, right)
            {
                return owned_and_controlled;
            }
            if let Some(graveyard_cards) =
                describe_two_owned_graveyard_card_types_condition(left, right)
            {
                return graveyard_cards;
            }
            if let Some(control_types_condition) =
                describe_you_control_two_card_types_condition(left, right)
            {
                return control_types_condition;
            }
            if let Some(control_and_hand_condition) =
                describe_shared_you_control_and_hand_condition(left, right)
            {
                return control_and_hand_condition;
            }
            if let Some(spell_cast_condition) = describe_both_spell_cast_condition(left, right) {
                return spell_cast_condition;
            }
            if let Some(counter_spell_gate) = describe_missing_counter_spell_cast_gate(left, right)
            {
                return counter_spell_gate;
            }
            if let Some(source_activity_condition) =
                describe_source_neither_attacked_nor_entered_condition(left, right)
            {
                return source_activity_condition;
            }
            if let Some(exploit_condition) =
                describe_source_exploited_triggering_condition(left, right)
            {
                return exploit_condition;
            }
            if let Some(exiled_counter_condition) =
                describe_source_exiled_with_counter_condition(left, right)
            {
                return exiled_counter_condition;
            }
            // "it was a permanent and it wasn't dealt damage this turn": a
            // last-known check that the object was a permanent, made on an
            // object that just left the battlefield, is necessarily true, so
            // only the other half reads (Faller's Faithful).
            if is_last_known_bare_permanent_condition(left) {
                return describe_condition(right);
            }
            if is_last_known_bare_permanent_condition(right) {
                return describe_condition(left);
            }
            // Avoid parentheses here: the semantic comparison pipeline strips parentheticals,
            // and these are just internal grouping markers, not oracle reminder text.
            format!("{} and {}", describe_condition(left), describe_condition(right))
        }
        Condition::Or(left, right) => {
            if let Some(states) = source_status_alternatives(condition) {
                return format!("{this_perm} is {states}", this_perm = ironsmith_core::filter_model::this_perm());
            }
            // "if you've played a land or cast a spell this turn from
            // anywhere other than your hand" (Spider-Man 2099): one
            // played-from-zone history per non-hand zone.
            {
                fn collect_played_zones(
                    condition: &Condition,
                    out: &mut Vec<(PlayerFilter, Zone)>,
                ) -> bool {
                    match condition {
                        Condition::Or(left, right) => {
                            collect_played_zones(left, out) && collect_played_zones(right, out)
                        }
                        Condition::TurnHistory(
                            ironsmith_core::TurnHistoryCondition::PlayerPlayedCardFromZoneThisTurn {
                                player,
                                zone,
                            },
                        ) => {
                            out.push((player.clone(), *zone));
                            true
                        }
                        _ => false,
                    }
                }
                let mut played = Vec::new();
                if collect_played_zones(condition, &mut played)
                    && let Some((player, _)) = played.first()
                    && played.iter().all(|(other, _)| other == player)
                    && !played.iter().any(|(_, zone)| *zone == Zone::Hand)
                    && [
                        Zone::Library,
                        Zone::Graveyard,
                        Zone::Exile,
                        Zone::Command,
                    ]
                    .iter()
                    .all(|zone| played.iter().any(|(_, played_zone)| played_zone == zone))
                {
                    let subject = if *player == PlayerFilter::You {
                        "you've".to_string()
                    } else {
                        format!("{} has", describe_player_filter(player))
                    };
                    return format!(
                        "{subject} played a land or cast a spell this turn from anywhere other than your hand"
                    );
                }
            }
            if let (Condition::TaggedObjectMatchedLastKnown(left_tag, _), Condition::TaggedObjectMatchedLastKnown(right_tag, _)) = (left.as_ref(), right.as_ref())
                && left_tag == right_tag
            {
                if let (
                    (_, Some(left_clause @ ConditionClause { subject: ConditionSubject::It, verb: ConditionVerb::Was, .. })),
                    (_, Some(right_clause @ ConditionClause { subject: ConditionSubject::It, verb: ConditionVerb::Was, .. })),
                ) = (describe_condition_clause(left), describe_condition_clause(right))
                {
                    // "it was attacking or blocking alone": a shared
                    // trailing qualifier.
                    if let Some(tail) = left_clause.shared_tail
                        && right_clause.shared_tail == Some(tail)
                    {
                        return format!(
                            "it was {} or {} {tail}",
                            left_clause.predicate, right_clause.predicate
                        );
                    }
                    return format!(
                        "it was {} or {}",
                        left_clause.predicate_with_tail(),
                        right_clause.predicate_with_tail()
                    );
                }
            }
            if matches!(left.as_ref(), Condition::PlayerControls { player: PlayerFilter::You, .. })
                && let Condition::PlayerTaggedObjectMatches {
                    player: PlayerFilter::You,
                    filter,
                    mode: crate::effect::TaggedObjectMatchMode::CurrentOrLastKnown,
                    ..
                } = right.as_ref()
                && filter.zone == Some(Zone::Hand)
                && filter.prior_effect_action_surface()
                    == Some(crate::effect::PriorEffectAction::Returned)
            {
                return format!(
                    "{} or {}",
                    describe_condition(left),
                    describe_returned_to_hand_this_way_predicate(&PlayerFilter::You, filter)
                );
            }
            if let (
                Condition::TurnHistory(
                    ironsmith_core::TurnHistoryCondition::PlayerCastSpellFromZoneThisTurn {
                        player: cast_player,
                        zone: cast_zone,
                    },
                ),
                Condition::TurnHistory(
                    ironsmith_core::TurnHistoryCondition::PlayerActivatedAbilityOfCardInZoneThisTurn {
                        player: activation_player,
                        zone: activation_zone,
                    },
                ),
            ) = (left.as_ref(), right.as_ref())
                && cast_player == activation_player
            {
                let subject = describe_history_player_subject(cast_player);
                let subject_and_auxiliary = if *cast_player == PlayerFilter::You {
                    "you've".to_string()
                } else {
                    format!(
                        "{} {}",
                        subject,
                        player_verb(&subject, "have", "has")
                    )
                };
                return format!(
                    "{subject_and_auxiliary} cast a spell from {} or activated an ability of a card in {} this turn",
                    describe_indefinite_history_zone(cast_zone),
                    describe_indefinite_history_zone(activation_zone)
                );
            }
            if let Some(behold_or_controlled) =
                describe_behold_or_controlled_subtype_condition(left, right)
            {
                return behold_or_controlled;
            }
            // "it's attacking or blocking" (Tromokratis): two predicates of
            // the same source share the subject.
            if matches!(
                left.as_ref(),
                Condition::SourceIsAttacking | Condition::SourceMatches(_)
            ) && matches!(
                right.as_ref(),
                Condition::SourceIsAttacking | Condition::SourceMatches(_)
            ) {
                let left_text = describe_condition(left);
                let right_text = describe_condition(right);
                let state = |text: &str| -> Option<String> {
                    [format!("{this_src} is ", this_src = ironsmith_core::filter_model::this_src()), format!("{this_perm} is ", this_perm = ironsmith_core::filter_model::this_perm()), "it's ".to_string()]
                        .iter()
                        .find_map(|prefix| text.strip_prefix(prefix.as_str()))
                        .map(str::to_string)
                };
                if let (Some(left_state), Some(right_state)) =
                    (state(&left_text), state(&right_text))
                    && [left_text.as_str(), right_text.as_str()]
                        .iter()
                        .any(|text| matches!(*text, "it's attacking" | "it's blocking"))
                {
                    return format!("{this_src} is {left_state} or {right_state}", this_src = ironsmith_core::filter_model::this_src());
                }
            }
            let mut ordinal_fragments = Vec::new();
            if let Some(left_player) =
                collect_triggering_spell_ordinal_fragments(left, &mut ordinal_fragments)
                && let Some(right_player) =
                    collect_triggering_spell_ordinal_fragments(right, &mut ordinal_fragments)
                && left_player == right_player
                && ordinal_fragments.len() > 1
            {
                return describe_triggering_spell_ordinal_sentence(
                    &left_player,
                    &ordinal_fragments,
                );
            }
            if let (
                Condition::ThisAbilityResolvedThisTurnExactly(left_count),
                Condition::ThisAbilityResolvedThisTurnExactly(right_count),
            ) = (left.as_ref(), right.as_ref())
            {
                return format!(
                    "this is the {} or {} time this ability has resolved this turn",
                    ordinal_number_word(*left_count),
                    ordinal_number_word(*right_count),
                );
            }
            if let (
                Condition::ValueComparison {
                    left: Value::CardsInHand(left_player),
                    operator: crate::effect::ValueComparisonOperator::Equal,
                    right: Value::Fixed(left_count),
                },
                Condition::ValueComparison {
                    left: Value::CardsInHand(right_player),
                    operator: crate::effect::ValueComparisonOperator::Equal,
                    right: Value::Fixed(right_count),
                },
            ) = (left.as_ref(), right.as_ref())
                && left_player == right_player
                && *left_count >= 0
                && *right_count >= 0
            {
                let subject = describe_player_filter(left_player);
                let left_count =
                    number_word(*left_count).unwrap_or_else(|| left_count.to_string());
                let right_count =
                    number_word(*right_count).unwrap_or_else(|| right_count.to_string());
                return that_player_condition_clause(
                    left_player,
                    ConditionVerb::Has,
                    &format!("exactly {left_count} or exactly {right_count} cards in hand"),
                    format!(
                        "{} {} exactly {} or exactly {} cards in hand",
                        subject,
                        player_verb(&subject, "have", "has"),
                        left_count,
                        right_count,
                    ),
                );
            }
            let is_you_life_change = |condition: &Condition, gained: bool| {
                matches!(
                    condition,
                    Condition::ValueComparison {
                        left: Value::LifeGainedThisTurn(PlayerFilter::You),
                        operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                        right: Value::Fixed(1),
                    } if gained
                ) || matches!(
                    condition,
                    Condition::ValueComparison {
                        left: Value::LifeLostThisTurn(PlayerFilter::You),
                        operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                        right: Value::Fixed(1),
                    } if !gained
                )
            };
            if (is_you_life_change(left, true) && is_you_life_change(right, false))
                || (is_you_life_change(right, true) && is_you_life_change(left, false))
            {
                return "you gained or lost life this turn".to_string();
            }
            if let Some(initiative_gate) = describe_you_or_attacked_player_initiative_condition(left, right)
            {
                return initiative_gate;
            }
            if let Some(origin_gate) =
                describe_triggering_graveyard_origin_or_condition(left, right)
            {
                return origin_gate;
            }
            format!("{} or {}", describe_condition(left), describe_condition(right))
        }
    }
}

/// The color words of a filter that constrains nothing but color, ignoring the
/// presentation-only demonstrative surface and the default battlefield zone.
/// Such a filter is an adjective in oracle wording ("is green"), never a
/// classified noun ("is a green permanent").
fn bare_color_adjective_words(filter: &ObjectFilter) -> Option<String> {
    let colors = filter.colors?;
    let mut bare = filter.clone();
    bare.colors = None;
    bare.set_demonstrative_antecedent_surface(None);
    if matches!(bare.zone, Some(Zone::Battlefield)) {
        bare.zone = None;
    }
    if bare != ObjectFilter::default() && bare != ObjectFilter::permanent() {
        return None;
    }
    let color_words = crate::color::Color::ALL
        .into_iter()
        .filter(|color| colors.contains(*color))
        .map(|color| color.name().to_ascii_lowercase())
        .collect::<Vec<_>>();
    (!color_words.is_empty()).then(|| color_words.join(" or "))
}

/// A last-known check that the object was a permanent, with no other
/// characteristic.
fn is_last_known_bare_permanent_condition(condition: &Condition) -> bool {
    let Condition::TaggedObjectMatchedLastKnown(_, filter) = condition else {
        return false;
    };
    let mut bare = filter.clone();
    if matches!(bare.zone, Some(Zone::Battlefield)) {
        bare.zone = None;
    }
    bare == ObjectFilter::permanent() || bare == ObjectFilter::default()
}

/// A last-known reading of a tagged object: either a predicate of the bare
/// pronoun ("it" + "was a Human") that a caller may restate with the
/// object's authored antecedent ("that creature was a Human"), or a sentence
/// that already names its own subject.
enum LastKnownReading {
    Pronoun(LastKnownVerb, LastKnownState),
    Sentence(String),
}

/// The verb of a last-known predicate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LastKnownVerb {
    Was,
    Wasnt,
    Had,
    DidntHave,
}

impl LastKnownVerb {
    fn text(self) -> &'static str {
        match self {
            Self::Was => "was",
            Self::Wasnt => "wasn't",
            Self::Had => "had",
            Self::DidntHave => "didn't have",
        }
    }
}

/// What follows the verb of a last-known predicate.
struct LastKnownState {
    state: String,
    /// The state held of the object alone ("attacking alone", CR 506.5).
    alone: bool,
}

impl LastKnownState {
    fn of(state: impl Into<String>) -> Self {
        Self { state: state.into(), alone: false }
    }

    fn text(&self) -> String {
        if self.alone { format!("{} alone", self.state) } else { self.state.clone() }
    }
}

impl LastKnownReading {
    fn into_text(self) -> String {
        match self {
            Self::Pronoun(verb, state) => format!("it {} {}", verb.text(), state.text()),
            Self::Sentence(sentence) => sentence,
        }
    }
}

fn describe_last_known_tagged_object_condition(tag: &TagKey, filter: &ObjectFilter) -> String {
    describe_last_known_tagged_object_condition_about(tag, filter, None)
}

/// [`describe_last_known_tagged_object_condition`], naming the object by
/// `antecedent` wherever the reading would name it by the filter's own
/// demonstrative ("the exploited creature had power 3 or greater").
fn describe_last_known_tagged_object_condition_about(
    tag: &TagKey,
    filter: &ObjectFilter,
    antecedent: Option<&str>,
) -> String {
    match last_known_tagged_object_reading_about(tag, filter, antecedent) {
        LastKnownReading::Pronoun(LastKnownVerb::Was, state) => {
            report_condition_clause(ConditionClause {
                subject: ConditionSubject::It,
                verb: ConditionVerb::Was,
                predicate: state.state,
                shared_tail: state.alone.then_some("alone"),
            })
        }
        reading => reading.into_text(),
    }
}

fn last_known_tagged_object_reading(tag: &TagKey, filter: &ObjectFilter) -> LastKnownReading {
    last_known_tagged_object_reading_about(tag, filter, None)
}

fn last_known_tagged_object_reading_about(
    tag: &TagKey,
    filter: &ObjectFilter,
    antecedent: Option<&str>,
) -> LastKnownReading {
    use LastKnownReading::Sentence;
    use LastKnownVerb::{DidntHave, Had, Was, Wasnt};
    #[allow(non_snake_case)]
    fn Pronoun(verb: LastKnownVerb, state: impl Into<String>) -> LastKnownReading {
        LastKnownReading::Pronoun(verb, LastKnownState::of(state))
    }
    let antecedent_phrase = |surface: ironsmith_core::DemonstrativeAntecedentSurface| {
        antecedent.unwrap_or(surface.phrase()).to_string()
    };
    // "if it wasn't cast this way" (Beseech the Mirror): the referenced card
    // is identical to the spell an earlier cast instruction produced.
    if filter.prior_effect_action_surface() == Some(crate::effect::PriorEffectAction::Cast)
        && let [constraint] = filter.tagged_constraints.as_slice()
        && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
        && constraint.tag.as_str() == "__it__"
        && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
            tagged_constraints: Vec::new(),
            union_surface: Default::default(),
            zone: None,
            ..ironsmith_core::filter_model::ObjectFilterFields::from(filter.clone())
        })) == ObjectFilter::default()
    {
        return Pronoun(Was, "cast this way");
    }
    if filter.has_nonbasic_land_type {
        return Sentence("that land had a nonbasic land type".to_string());
    }
    // "if it didn't have decayed" (Wilhelt, the Rotcleaver): a permanent
    // lacking one keyword is that keyword's absence.
    if let [marker] = filter.excluded_ability_markers.as_slice() {
        let mut bare = filter.clone();
        bare.excluded_ability_markers.clear();
        if matches!(bare.zone, Some(Zone::Battlefield)) {
            bare.zone = None;
        }
        if bare == ObjectFilter::permanent() || bare == ObjectFilter::default() {
            return Pronoun(DidntHave, marker.to_string());
        }
    }
    // A bare controller predicate reads as agency in oracle: "If you
    // controlled it" / "If you controlled that creature", not "it was a
    // permanent you control".
    if filter.controller == Some(PlayerFilter::You) {
        let mut bare = filter.clone();
        bare.controller = None;
        bare.set_demonstrative_antecedent_surface(None);
        if matches!(bare.zone, Some(Zone::Battlefield)) {
            bare.zone = None;
        }
        if bare == ObjectFilter::default() {
            let subject = filter
                .demonstrative_antecedent_surface()
                .map(|surface| surface.phrase().to_string())
                .unwrap_or_else(|| "it".to_string());
            return Sentence(format!("you controlled {subject}"));
        }
    }
    // "If that spell was all colors" (Jenson Carthalion).
    if let Some(all_colors) = filter.all_colors {
        let mut remainder = filter.clone();
        remainder.all_colors = None;
        remainder.set_demonstrative_antecedent_surface(None);
        if remainder == ObjectFilter::default() {
            let verb = if all_colors { Was } else { Wasnt };
            return match filter.demonstrative_antecedent_surface() {
                Some(surface) => Sentence(format!(
                    "{} {} all colors",
                    antecedent_phrase(surface),
                    verb.text()
                )),
                None => Pronoun(verb, "all colors"),
            };
        }
    }
    if let Some(surface) = filter.demonstrative_antecedent_surface() {
        let mut quality = filter.clone();
        quality.set_demonstrative_antecedent_surface(None);
        if let Some(property) =
            describe_demonstrative_object_property(&antecedent_phrase(surface), &quality, true)
        {
            return Sentence(property);
        }
        if let Some(power) = &filter.power {
            let mut remainder = filter.clone();
            remainder.power = None;
            remainder.set_demonstrative_antecedent_surface(None);
            if remainder == ObjectFilter::default() {
                let comparison = describe_filter_comparison_clause(power);
                return Sentence(format!("{} had power {}", antecedent_phrase(surface), comparison));
            }
        }
        if let Some(toughness) = &filter.toughness {
            let mut remainder = filter.clone();
            remainder.toughness = None;
            remainder.set_demonstrative_antecedent_surface(None);
            if remainder == ObjectFilter::default() {
                let comparison = describe_filter_comparison_clause(toughness);
                return Sentence(format!("{} had toughness {}", antecedent_phrase(surface), comparison));
            }
        }
    }
    if let Some(surface) = filter.demonstrative_antecedent_surface() {
        let mut unhinted = filter.clone();
        unhinted.set_demonstrative_antecedent_surface(None);
        if let LastKnownReading::Pronoun(verb, state) =
            last_known_tagged_object_reading(tag, &unhinted)
        {
            return Sentence(format!(
                "{} {} {}",
                antecedent_phrase(surface),
                verb.text(),
                state.text()
            ));
        }
    }
    // "If the sacrificed permanent was a Vehicle" names the cost object.
    if let Some(surface) = filter.additional_cost_object_surface() {
        let mut unhinted = filter.clone();
        unhinted.set_additional_cost_object_surface(None);
        // "if the exiled creature was a Thrull" (Soul Exchange): the cost
        // object's noun already names its card type, and the paid object can
        // be a token, so only the subtype is the predicate.
        {
            let mut bare = unhinted.clone();
            let subtypes = std::mem::take(&mut bare.subtypes);
            bare.card_types.clear();
            bare.set_explicit_card_type_noun(None);
            bare.set_explicit_card_noun(false);
            if matches!(bare.zone, Some(Zone::Battlefield)) {
                bare.zone = None;
            }
            if !subtypes.is_empty()
                && unhinted.card_types.len() <= 1
                && bare == ObjectFilter::default()
            {
                let names = subtypes
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(" or ");
                return Sentence(format!(
                    "{} was {}",
                    surface.description(),
                    with_indefinite_article(&names)
                ));
            }
        }
        if let LastKnownReading::Pronoun(verb, state) =
            last_known_tagged_object_reading(tag, &unhinted)
        {
            return Sentence(format!(
                "{} {} {}",
                surface.description(),
                verb.text(),
                state.text()
            ));
        }
    }
    // "if it was attacking alone" / "blocking alone" (CR 506.5): the
    // last-known combat-alone state, not a classified noun.
    {
        let mut bare = filter.clone();
        if matches!(bare.zone, Some(Zone::Battlefield)) {
            bare.zone = None;
        }
        let attacking_alone = std::mem::take(&mut bare.attacking_alone);
        let blocking_alone = std::mem::take(&mut bare.blocking_alone);
        if attacking_alone != blocking_alone {
            if attacking_alone {
                bare.attacking = false;
            } else {
                bare.blocking = false;
            }
            if bare == ObjectFilter::default() {
                return LastKnownReading::Pronoun(
                    Was,
                    LastKnownState {
                        state: if attacking_alone { "attacking" } else { "blocking" }.to_string(),
                        alone: true,
                    },
                );
            }
        }
    }
    // A bare state filter is an adjective predicate in oracle ("If it was
    // tapped"), not a classified noun ("it was a tapped permanent").
    {
        let mut rest = filter.clone();
        if matches!(rest.zone, Some(Zone::Battlefield)) {
            rest.zone = None;
        }
        rest.union_surface = Default::default();
        let state = match (rest.tapped, rest.untapped, rest.attacking, rest.blocking) {
            (true, false, false, false) => Some("tapped"),
            (false, true, false, false) => Some("untapped"),
            (false, false, true, false) => Some("attacking"),
            (false, false, false, true) => Some("blocking"),
            _ => None,
        };
        if let Some(state) = state {
            rest.tapped = false;
            rest.untapped = false;
            rest.attacking = false;
            rest.blocking = false;
            if rest == ObjectFilter::default() {
                return Pronoun(Was, state);
            }
        }
    }
    // A bare color set is an adjective predicate in oracle ("If it was blue
    // or black"), not a classified noun ("it was a blue or black permanent").
    if let Some(colors) = filter.colors {
        let mut bare = filter.clone();
        bare.colors = None;
        if matches!(bare.zone, Some(Zone::Battlefield)) {
            bare.zone = None;
        }
        if bare == ObjectFilter::default() {
            let color_words = crate::color::Color::ALL
                .into_iter()
                .filter(|color| colors.contains(*color))
                .map(|color| color.name().to_ascii_lowercase())
                .collect::<Vec<_>>();
            if !color_words.is_empty() {
                return Pronoun(Was, color_words.join(" or "));
            }
        }
    }
    // A bare mana-value bound reads as a property of the object ("If its
    // mana value was 3 or less"), not a classified noun ("it was a
    // permanent with mana value 3 or less").
    if let Some(mana_value) = &filter.mana_value {
        let mut bare = filter.clone();
        bare.mana_value = None;
        if matches!(bare.zone, Some(Zone::Battlefield)) {
            bare.zone = None;
        }
        if bare == ObjectFilter::default() {
            let comparison = describe_filter_comparison_tail(mana_value);
            if crate::cards::is_sentence_helper_tag(tag.as_str(), "exiled") {
                return Pronoun(Had, format!("mana value {comparison}"));
            }
            return Sentence(format!("its mana value was {comparison}"));
        }
    }
    // "If that Equipment was attached to a creature" (Unforge): an
    // untyped attachment state reads as the state itself, not as a
    // reclassified "permanent attached to ...".
    if filter.attached_to_object.is_some() || filter.attached_to_player.is_some() {
        let mut bare = filter.clone();
        bare.attached_to_object = None;
        bare.attached_to_player = None;
        if matches!(bare.zone, Some(Zone::Battlefield)) {
            bare.zone = None;
        }
        let phrase = filter.describe();
        if (bare == ObjectFilter::default() || bare == ObjectFilter::permanent())
            && phrase.has_generic_head()
            && let Some(attachment) = phrase.after_leading_head()
        {
            return Pronoun(Was, attachment.trim_start());
        }
    }
    // Last-known predicates retain an explicit pronoun subject. Action tags
    // describe how that object reached its last-known state, but must not
    // replace `it was` with a new event-subject sentence.
    if this_way_action_from_tag(tag).is_some() {
        return Pronoun(Was, ensure_indefinite_article(&filter.description()));
    }
    // "if its power was 3 or greater" (Deathknell Berserker): a last-known
    // power/toughness check reads in the past.
    if is_implicit_reference_tag(tag.as_str())
        && let Some(pt) = describe_implicit_tagged_object_pt_condition_in_tense("it", filter, true)
    {
        return Sentence(pt);
    }
    let (current, clause) = describe_condition_clause(&Condition::TaggedObjectMatches(
        tag.clone(),
        filter.clone(),
    ));
    match clause {
        Some(ConditionClause {
            subject: ConditionSubject::It | ConditionSubject::ThatObject,
            verb: ConditionVerb::Is,
            predicate,
            shared_tail: None,
        }) => Pronoun(Was, predicate),
        _ => Sentence(current),
    }
}

/// Render a characteristic-only predicate against an explicitly preserved
/// antecedent noun. These filters describe a property of the referenced
/// object ("that creature has toughness ..."), not a second classification
/// of it ("that creature is a permanent with toughness ...").
fn describe_demonstrative_object_property(
    subject: &str,
    filter: &ObjectFilter,
    past: bool,
) -> Option<String> {
    fn comparison_tail(comparison: &ironsmith_core::FilterComparison) -> String {
        describe_filter_comparison_tail(comparison)
    }

    if filter.attacking {
        let mut remainder = filter.clone();
        remainder.attacking = false;
        if remainder == ObjectFilter::default() {
            return Some(format!(
                "{subject} {} attacking",
                if past { "was" } else { "is" }
            ));
        }
    }

    if filter.excluded_supertypes == [Supertype::Basic] {
        let mut remainder = filter.clone();
        remainder.excluded_supertypes.clear();
        if remainder == ObjectFilter::default() {
            return Some(format!(
                "{subject} {} nonbasic",
                if past { "was" } else { "is" }
            ));
        }
    }

    let verb = if past { "had" } else { "has" };

    if let Some(power) = &filter.power {
        let mut remainder = filter.clone();
        remainder.power = None;
        if remainder == ObjectFilter::default() {
            let label = match filter.power_reference {
                ironsmith_core::PtReference::Effective => "power",
                ironsmith_core::PtReference::Base => "base power",
            };
            return Some(format!(
                "{subject} {verb} {label} {}",
                comparison_tail(power)
            ));
        }
    }
    if let Some(toughness) = &filter.toughness {
        let mut remainder = filter.clone();
        remainder.toughness = None;
        if remainder == ObjectFilter::default() {
            let label = match filter.toughness_reference {
                ironsmith_core::PtReference::Effective => "toughness",
                ironsmith_core::PtReference::Base => "base toughness",
            };
            return Some(format!(
                "{subject} {verb} {label} {}",
                comparison_tail(toughness)
            ));
        }
    }
    if let Some(mana_value) = &filter.mana_value {
        let mut remainder = filter.clone();
        remainder.mana_value = None;
        if remainder == ObjectFilter::default() {
            return Some(format!(
                "{subject} {verb} mana value {}",
                comparison_tail(mana_value)
            ));
        }
    }
    if let Some(counter) = filter.with_counter {
        let mut remainder = filter.clone();
        remainder.with_counter = None;
        if remainder == ObjectFilter::default() {
            return Some(format!(
                "{subject} {verb} {} on it",
                describe_counter_constraint_phrase(counter)
            ));
        }
    }

    None
}

pub(crate) fn describe_implicit_tagged_object_state_condition(
    subject: &str,
    filter: &ObjectFilter,
) -> Option<String> {
    describe_implicit_tagged_object_state_condition_in_tense(subject, filter, false)
}

/// The object's combat or tap state, in the present ("it's tapped") or, for
/// a last-known reading, the past ("it was tapped").
pub(crate) fn describe_implicit_tagged_object_state_condition_in_tense(
    subject: &str,
    filter: &ObjectFilter,
    past: bool,
) -> Option<String> {
    let mut base = filter.clone();
    base.attacking = false;
    base.attacking_battle = false;
    base.nonattacking = false;
    base.blocking = false;
    base.nonblocking = false;
    base.blocked = false;
    base.unblocked = false;
    base.tapped = false;
    base.untapped = false;
    if base != ObjectFilter::default()
        && base != ObjectFilter::permanent()
        && base != ObjectFilter::creature()
    {
        return None;
    }

    // The subject-verb pair: "it's" / "it isn't" / "it was" / "it wasn't",
    // and "<subject> is" or "that object is" for other subjects.
    let state = |negated: bool, named_subject: bool, state: &str| -> String {
        let verb = match (past, negated) {
            (false, false) => "is",
            (false, true) => "isn't",
            (true, false) => "was",
            (true, true) => "wasn't",
        };
        let tense = if past { ConditionVerb::Was } else { ConditionVerb::Is };
        if subject == "it" {
            if !negated {
                condition_clause(ConditionSubject::It, tense, state)
            } else {
                format!("it {verb} {state}")
            }
        } else if negated {
            if named_subject {
                format!("{subject} {verb} {state}")
            } else {
                format!("that object {verb} {state}")
            }
        } else if named_subject {
            condition_clause(ConditionSubject::Named(subject.to_string()), tense, state)
        } else {
            condition_clause(ConditionSubject::ThatObject, tense, state)
        }
    };
    if filter.tapped {
        return Some(state(false, true, "tapped"));
    }
    if filter.untapped {
        return Some(state(false, true, "untapped"));
    }
    // "If it's attacking a battle" (Rampaging Geoderm).
    if filter.attacking_battle {
        return Some(state(false, true, "attacking a battle"));
    }
    if filter.attacking {
        return Some(condition_clause(
            ConditionSubject::It,
            if past { ConditionVerb::Was } else { ConditionVerb::Is },
            "attacking",
        ));
    }
    if filter.nonattacking {
        return Some(state(true, false, "attacking"));
    }
    if filter.blocking {
        return Some(state(false, false, "blocking"));
    }
    if filter.nonblocking {
        return Some(state(true, false, "blocking"));
    }
    if filter.blocked {
        return Some(state(false, false, "blocked"));
    }
    if filter.unblocked {
        return Some(state(false, false, "unblocked"));
    }

    None
}

pub(crate) fn is_implicit_object_identity_filter(filter: &ObjectFilter) -> bool {
    filter == &ObjectFilter::default()
        || filter == &ObjectFilter::permanent()
        || filter == &ObjectFilter::permanent_card()
        || filter == &ObjectFilter::creature()
}

pub(crate) fn describe_triggering_graveyard_origin_condition(
    subject: &str,
    filter: &ObjectFilter,
) -> Option<String> {
    if filter.any_of.len() != 2 {
        return None;
    }

    let branches = filter
        .any_of
        .iter()
        .map(triggering_graveyard_origin_filter_branch)
        .collect::<Option<Vec<_>>>()?;
    describe_triggering_graveyard_origin_from_branches(subject, &branches)
}

pub(crate) fn triggering_graveyard_origin_filter_branch(
    filter: &ObjectFilter,
) -> Option<(Option<PlayerFilter>, Option<PlayerFilter>)> {
    let mut base = filter.clone();
    let owner = base.owner.take();
    let cast_by = base.cast_by.take();
    is_implicit_object_identity_filter(&base).then_some((cast_by, owner))
}

pub(crate) fn describe_triggering_graveyard_origin_or_condition(
    left: &Condition,
    right: &Condition,
) -> Option<String> {
    fn branch(condition: &Condition) -> Option<(Option<PlayerFilter>, Option<PlayerFilter>)> {
        let Condition::TaggedObjectMatches(tag, filter) = condition else {
            return None;
        };
        (tag.as_str() == "triggering")
            .then(|| triggering_graveyard_origin_filter_branch(filter))
            .flatten()
    }

    let branches = vec![branch(left)?, branch(right)?];
    describe_triggering_graveyard_origin_from_branches("that object", &branches)
}

pub(crate) fn describe_triggering_graveyard_origin_from_branches(
    subject: &str,
    branches: &[(Option<PlayerFilter>, Option<PlayerFilter>)],
) -> Option<String> {
    let entered = branches.iter().find(|(cast_by, _)| cast_by.is_none())?;
    let cast = branches.iter().find(|(cast_by, _)| cast_by.is_some())?;
    let caster = cast.0.as_ref()?;
    let entered_origin = describe_graveyard_origin_phrase(entered.1.as_ref());
    let cast_origin = describe_graveyard_origin_phrase(cast.1.as_ref().or(entered.1.as_ref()));
    let caster = describe_player_filter(caster);

    Some(format!(
        "{subject} entered from {entered_origin} or {caster} cast it from {cast_origin}"
    ))
}

pub(crate) fn describe_graveyard_origin_phrase(owner: Option<&PlayerFilter>) -> String {
    match owner {
        None | Some(PlayerFilter::Any) => "a graveyard".to_string(),
        Some(PlayerFilter::You) => "your graveyard".to_string(),
        Some(PlayerFilter::Opponent) => "an opponent's graveyard".to_string(),
        Some(PlayerFilter::NotYou) => "a graveyard other than yours".to_string(),
        Some(player) => format!("{}'s graveyard", describe_player_filter(player)),
    }
}

pub(crate) fn describe_implicit_tagged_object_any_of_condition(
    tag: &crate::TagKey,
    filter: &ObjectFilter,
) -> Option<String> {
    if filter.any_of.is_empty() {
        return None;
    }

    let clauses = filter
        .any_of
        .iter()
        .map(|branch| {
            describe_condition(&Condition::TaggedObjectMatches(tag.clone(), branch.clone()))
        })
        .collect::<Vec<_>>();
    Some(join_with_or(&clauses))
}

pub(crate) fn describe_implicit_tagged_object_quality_condition(
    subject: &str,
    filter: &ObjectFilter,
) -> Option<String> {
    let mut base = filter.clone();
    base.historic = false;
    base.nonhistoric = false;
    base.didnt_attack_this_turn = false;
    base.didnt_enter_battlefield_this_turn = false;
    base.entered_battlefield_this_turn = false;
    base.entered_battlefield_controller = None;
    base.supertypes.clear();
    if !is_implicit_object_identity_filter(&base) {
        return None;
    }

    if filter.supertypes.as_slice() == [crate::types::Supertype::Legendary] {
        return Some(condition_clause(
            if subject == "it" { ConditionSubject::It } else { ConditionSubject::ThatObject },
            ConditionVerb::Is,
            "legendary",
        ));
    }

    if filter.historic {
        return Some(condition_clause(
            if subject == "it" { ConditionSubject::It } else { ConditionSubject::ThatObject },
            ConditionVerb::Was,
            "historic",
        ));
    }
    if filter.nonhistoric {
        return Some(if subject == "it" {
            "it wasn't historic".to_string()
        } else {
            "that object wasn't historic".to_string()
        });
    }
    if filter.didnt_attack_this_turn && filter.didnt_enter_battlefield_this_turn {
        return Some(format!("{subject} didn't attack or enter this turn"));
    }
    if filter.didnt_attack_this_turn {
        return Some(format!("{subject} didn't attack this turn"));
    }
    if filter.didnt_enter_battlefield_this_turn {
        return Some(format!("{subject} didn't enter this turn"));
    }
    if filter.entered_battlefield_this_turn || filter.entered_battlefield_controller.is_some() {
        let entered_subject = if subject == "it" { "it" } else { "that object" };
        if let Some(controller) = &filter.entered_battlefield_controller {
            let controller = describe_player_filter(controller);
            return Some(format!(
                "{entered_subject} entered under {controller}'s control this turn"
            ));
        }
        return Some(format!("{entered_subject} entered this turn"));
    }

    None
}

pub(crate) fn describe_implicit_tagged_object_pt_condition(
    subject: &str,
    filter: &ObjectFilter,
) -> Option<String> {
    describe_implicit_tagged_object_pt_condition_in_tense(subject, filter, false)
}

/// The object's power/toughness predicate, in the present ("its power is 3
/// or greater") or, for a last-known reading, the past ("its power was 3 or
/// greater", Deathknell Berserker).
pub(crate) fn describe_implicit_tagged_object_pt_condition_in_tense(
    subject: &str,
    filter: &ObjectFilter,
    past: bool,
) -> Option<String> {
    let (is, are, arent) = if past { ("was", "were", "weren't") } else { ("is", "are", "aren't") };
    let comparison = |comparison: &ironsmith_core::FilterComparison| {
        format!("{is} {}", describe_filter_comparison_tail(comparison))
    };
    let mut base = filter.clone();
    base.power = None;
    base.power_parity = None;
    base.power_reference = ironsmith_core::PtReference::default();
    base.power_relative_to_source = None;
    base.power_greater_than_base_power = false;
    base.power_comparison_to_base = None;
    base.power_toughness_relation = None;
    base.toughness = None;
    base.toughness_reference = ironsmith_core::PtReference::default();
    base.total_power_toughness = None;
    if !is_implicit_object_identity_filter(&base) {
        return None;
    }

    // With no known noun for the triggering object, the possessive is the
    // pronoun ("Then if its power is 10 or greater", Level Up), never the
    // placeholder "that object's".
    let possessive = match crate::compiled_text::normalize_common::triggering_stack_object_noun() {
        Some(noun) if subject != "it" => format!("that {noun}'s"),
        _ => "its".to_string(),
    };

    if let (Some(power), Some(toughness)) = (&filter.power, &filter.toughness)
        && let (
            ironsmith_core::FilterComparison::Equal(power),
            ironsmith_core::FilterComparison::Equal(toughness),
        ) = (power, toughness)
        && filter.power_reference == filter.toughness_reference
    {
        let label = match filter.power_reference {
            ironsmith_core::PtReference::Effective => "power and toughness",
            ironsmith_core::PtReference::Base => "base power and toughness",
        };
        return Some(format!("{possessive} {label} {are} {power}/{toughness}"));
    }

    if let Some(power) = &filter.power {
        let label = match filter.power_reference {
            ironsmith_core::PtReference::Effective => "power",
            ironsmith_core::PtReference::Base => "base power",
        };
        return Some(format!("{possessive} {label} {}", comparison(power)));
    }
    if filter.power_greater_than_base_power {
        return Some(format!("{possessive} power {is} greater than its base power"));
    }
    if let Some(operator) = filter.power_comparison_to_base {
        let relation = match operator {
            ironsmith_core::ValueComparisonOperator::GreaterThan => "greater than",
            ironsmith_core::ValueComparisonOperator::GreaterThanOrEqual => "greater than or equal to",
            ironsmith_core::ValueComparisonOperator::Equal => "equal to",
            ironsmith_core::ValueComparisonOperator::LessThan => "less than",
            ironsmith_core::ValueComparisonOperator::LessThanOrEqual => "less than or equal to",
            ironsmith_core::ValueComparisonOperator::NotEqual => "different from",
        };
        return Some(format!("{possessive} power {is} {relation} its base power"));
    }
    if let Some(relation) = filter.power_toughness_relation {
        return Some(match relation {
            ironsmith_core::PowerToughnessRelation::PowerGreaterThanToughness => {
                format!("{possessive} power {is} greater than its toughness")
            }
            ironsmith_core::PowerToughnessRelation::ToughnessGreaterThanPower => {
                format!("{possessive} toughness {is} greater than its power")
            }
            ironsmith_core::PowerToughnessRelation::NotEqual => {
                format!("{possessive} power and toughness {arent} equal")
            }
        });
    }
    if let Some(relation) = filter.power_relative_to_source {
        return Some(match relation {
            ironsmith_core::SourcePowerRelation::LessThanSource => {
                format!("{possessive} power {is} less than this creature's power")
            }
        });
    }
    if let Some(toughness) = &filter.toughness {
        let label = match filter.toughness_reference {
            ironsmith_core::PtReference::Effective => "toughness",
            ironsmith_core::PtReference::Base => "base toughness",
        };
        return Some(format!("{possessive} {label} {}", comparison(toughness)));
    }
    if let Some(total) = &filter.total_power_toughness {
        return Some(format!("{possessive} total power and toughness {}", comparison(total)));
    }

    None
}

/// The comparison as a predicate: "is 3 or greater".
pub(crate) fn describe_filter_comparison_clause(
    comparison: &ironsmith_core::FilterComparison,
) -> String {
    format!("is {}", describe_filter_comparison_tail(comparison))
}

/// The comparison without its copula: "3 or greater", "less than X".
pub(crate) fn describe_filter_comparison_tail(
    comparison: &ironsmith_core::FilterComparison,
) -> String {
    match comparison {
        ironsmith_core::FilterComparison::GreaterThan(n) => format!("greater than {n}"),
        ironsmith_core::FilterComparison::GreaterThanOrEqual(n) => format!("{n} or greater"),
        ironsmith_core::FilterComparison::Equal(n) => format!("{n}"),
        ironsmith_core::FilterComparison::LessThan(n) => format!("less than {n}"),
        ironsmith_core::FilterComparison::LessThanOrEqual(n) => format!("{n} or less"),
        ironsmith_core::FilterComparison::NotEqual(n) => format!("not {n}"),
        ironsmith_core::FilterComparison::OneOf(values) => {
            let values = values.iter().map(i32::to_string).collect::<Vec<_>>();
            format!("{}", join_with_or(&values))
        }
        ironsmith_core::FilterComparison::LessThanExpr(value) => {
            format!("less than {}", describe_value(value))
        }
        // A literal bound reads as "N or less"/"N or greater" in oracle; the
        // spelled-out comparative only survives for computed values.
        ironsmith_core::FilterComparison::LessThanOrEqualExpr(value) => match value.as_ref() {
            Value::Fixed(n) => format!("{n} or less"),
            value => format!("less than or equal to {}", describe_value(value)),
        },
        ironsmith_core::FilterComparison::GreaterThanExpr(value) => {
            format!("greater than {}", describe_value(value))
        }
        ironsmith_core::FilterComparison::GreaterThanOrEqualExpr(value) => match value.as_ref() {
            Value::Fixed(n) => format!("{n} or greater"),
            value => format!("greater than or equal to {}", describe_value(value)),
        },
        ironsmith_core::FilterComparison::EqualExpr(value) => {
            format!("equal to {}", describe_value(value))
        }
        ironsmith_core::FilterComparison::NotEqualExpr(value) => {
            format!("not equal to {}", describe_value(value))
        }
    }
}

pub(crate) fn describe_implicit_tagged_object_fallback_condition(
    subject: &str,
    desc: &str,
) -> String {
    let phrase = ensure_indefinite_article(desc);
    if subject == "it" {
        condition_clause(ConditionSubject::It, ConditionVerb::Is, &phrase)
    } else {
        condition_clause(ConditionSubject::Named(subject.to_string()), ConditionVerb::Is, &phrase)
    }
}

pub(crate) fn tagged_condition_is_known_card_reference(tag: &crate::TagKey) -> bool {
    let tag = tag.as_str();
    tag == crate::tag::SOURCE_EXILED_TAG
        || crate::cards::is_sentence_helper_tag(tag, "exiled")
        || crate::cards::is_sentence_helper_tag(tag, "revealed")
}

pub(crate) fn simple_type_identity_condition_filter(filter: &ObjectFilter) -> bool {
    let mut stripped = filter.clone();
    // A printed-card identity uses face-up characteristics and excludes
    // tokens; those constraints are expressed by the renderer's "card" noun.
    if stripped.use_face_up_characteristics {
        stripped.use_face_up_characteristics = false;
        stripped.nontoken = false;
    }
    stripped.set_explicit_card_type_noun(None);
    stripped.card_types.clear();
    stripped.all_card_types.clear();
    stripped == ObjectFilter::default()
}

pub(crate) fn describe_you_or_attacked_player_initiative_condition(
    left: &Condition,
    right: &Condition,
) -> Option<String> {
    fn is_player_initiative(condition: &Condition, player: PlayerFilter) -> bool {
        matches!(
            condition,
            Condition::PlayerHasInitiative {
                player: condition_player
            } if *condition_player == player
        )
    }

    let matches_pair = (is_player_initiative(left, PlayerFilter::You)
        && is_player_initiative(right, PlayerFilter::Defending))
        || (is_player_initiative(left, PlayerFilter::Defending)
            && is_player_initiative(right, PlayerFilter::You));
    if !matches_pair {
        return None;
    }

    Some("you or a player you're attacking has the initiative".to_string())
}

pub(crate) fn describe_you_control_two_card_types_condition(
    left: &Condition,
    right: &Condition,
) -> Option<String> {
    fn controlled_single_card_type(condition: &Condition) -> Option<crate::types::CardType> {
        let Condition::PlayerControls { player, filter } = condition else {
            return None;
        };
        if *player != PlayerFilter::You
            || filter.card_types.len() != 1
            || filter.zone.is_some()
            || filter.controller.is_some()
            || filter.owner.is_some()
            || !filter.all_card_types.is_empty()
            || !filter.excluded_card_types.is_empty()
            || !filter.subtypes.is_empty()
            || !filter.supertypes.is_empty()
            || filter.colors.is_some()
            || filter.required_colors.is_some()
            || filter.sticker.is_some()
            || filter.power.is_some()
            || filter.toughness.is_some()
        {
            return None;
        }
        Some(filter.card_types[0])
    }

    let left_type = controlled_single_card_type(left)?;
    let right_type = controlled_single_card_type(right)?;
    if left_type == right_type {
        return None;
    }

    let left_text = with_indefinite_article(&left_type.to_string().to_ascii_lowercase());
    let right_text = with_indefinite_article(&right_type.to_string().to_ascii_lowercase());
    Some(format!("you control {left_text} and {right_text}"))
}

fn describe_two_owned_graveyard_card_types_condition(
    left: &Condition,
    right: &Condition,
) -> Option<String> {
    fn owned_graveyard_card_type(condition: &Condition) -> Option<crate::types::CardType> {
        let Condition::PlayerControls { player, filter } = condition else {
            return None;
        };
        if *player != PlayerFilter::You {
            return None;
        }
        let [card_type] = filter.card_types.as_slice() else {
            return None;
        };
        let expected = ObjectFilter::default()
            .in_zone(Zone::Graveyard)
            .owned_by(PlayerFilter::You)
            .with_type(*card_type);
        (filter == &expected).then_some(*card_type)
    }

    let left_type = owned_graveyard_card_type(left)?;
    let right_type = owned_graveyard_card_type(right)?;
    if left_type == right_type {
        return None;
    }

    let left = format!("{} card", left_type).to_ascii_lowercase();
    let right = format!("{} card", right_type).to_ascii_lowercase();
    Some(format!(
        "{} and {} are in your graveyard",
        with_indefinite_article(&left),
        with_indefinite_article(&right)
    ))
}

fn describe_player_owned_and_controlled_object(
    player: &PlayerFilter,
    filter: &ObjectFilter,
) -> Option<String> {
    if filter.controller.as_ref() != Some(player) || filter.owner.as_ref() != Some(player) {
        return None;
    }

    let mut described_filter = filter.clone();
    described_filter.controller = None;
    described_filter.owner = None;
    let description = described_filter.describe();
    let object = description.without_article();
    Some(with_indefinite_article(object))
}

fn describe_shared_player_owned_and_controlled_condition(
    left: &Condition,
    right: &Condition,
) -> Option<String> {
    let (
        Condition::PlayerControls {
            player: left_player,
            filter: left_filter,
        },
        Condition::PlayerControls {
            player: right_player,
            filter: right_filter,
        },
    ) = (left, right)
    else {
        return None;
    };
    if left_player != right_player {
        return None;
    }

    let left_object = describe_player_owned_and_controlled_object(left_player, left_filter)?;
    let right_object = describe_player_owned_and_controlled_object(right_player, right_filter)?;
    let subject = describe_player_filter(left_player);
    Some(format!(
        "{} both {} and {} {} and {}",
        subject,
        player_verb(&subject, "own", "owns"),
        player_verb(&subject, "control", "controls"),
        left_object,
        right_object
    ))
}

fn describe_player_controls_other_than_source(
    player: &PlayerFilter,
    filter: &ObjectFilter,
    negated: bool,
) -> Option<String> {
    if !filter.other || filter.source {
        return None;
    }
    let source_surface = filter.source_surface.as_ref()?.display_text();
    let subject = describe_player_filter(player);
    let mut base = filter.clone();
    if base
        .controller
        .as_ref()
        .is_some_and(|controller| controller == player)
    {
        base.controller = None;
    }
    base.other = false;
    base.source_surface = None;
    let object = base.describe().without_article().to_string();

    if negated {
        Some(format!(
            "{} {} no {} other than {source_surface}",
            subject,
            player_verb(&subject, "control", "controls"),
            pluralize_relative_object_phrase(&object),
        ))
    } else {
        Some(format!(
            "{} {} {} other than {source_surface}",
            subject,
            player_verb(&subject, "control", "controls"),
            with_indefinite_article(&object),
        ))
    }
}

fn describe_shared_you_control_and_hand_condition(
    left: &Condition,
    right: &Condition,
) -> Option<String> {
    fn is_you_control(condition: &Condition) -> bool {
        match condition {
            Condition::YouControl(_) => true,
            Condition::PlayerControls { player, .. }
            | Condition::PlayerControlsExactly { player, .. } => *player == PlayerFilter::You,
            Condition::Not(inner) => is_you_control(inner),
            _ => false,
        }
    }

    fn is_your_hand(condition: &Condition) -> bool {
        match condition {
            Condition::CardsInHandOrMore(_) => true,
            Condition::PlayerCardsInHandOrMore { player, .. }
            | Condition::PlayerCardsInHandOrFewer { player, .. } => *player == PlayerFilter::You,
            Condition::Not(inner) => is_your_hand(inner),
            _ => false,
        }
    }

    if !((is_you_control(left) && is_your_hand(right))
        || (is_your_hand(left) && is_you_control(right)))
    {
        return None;
    }

    let left_text = describe_condition(left);
    let (_, right_clause) = describe_condition_clause(right);
    let right_clause = right_clause.filter(|clause| {
        clause.subject == ConditionSubject::You && clause.verb == ConditionVerb::Have
    })?;
    Some(format!("{left_text} and have {}", right_clause.predicate))
}

pub(crate) fn describe_source_exploited_triggering_condition(
    left: &Condition,
    right: &Condition,
) -> Option<String> {
    fn is_exploited_triggering(condition: &Condition) -> bool {
        let Condition::TaggedObjectMatches(tag, filter) = condition else {
            return false;
        };
        tag.as_str() == crate::tag::EXPLOITED_TAG
            && filter.tagged_constraints.iter().any(|constraint| {
                constraint.tag.as_str() == "triggering"
                    && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            })
    }

    fn is_exploiter_source(condition: &Condition) -> bool {
        let Condition::TaggedObjectMatches(tag, filter) = condition else {
            return false;
        };
        tag.as_str() == crate::tag::EXPLOITER_TAG && filter.source
    }

    if (is_exploited_triggering(left) && is_exploiter_source(right))
        || (is_exploited_triggering(right) && is_exploiter_source(left))
    {
        Some("it exploited that creature".to_string())
    } else {
        None
    }
}

pub(crate) fn describe_source_neither_attacked_nor_entered_condition(
    left: &Condition,
    right: &Condition,
) -> Option<String> {
    fn is_not_source_attacked(condition: &Condition) -> bool {
        matches!(condition, Condition::Not(inner) if matches!(inner.as_ref(), Condition::SourceAttackedThisTurn))
    }

    fn is_not_source_came_under_your_control(condition: &Condition) -> bool {
        matches!(
            condition,
            Condition::Not(inner)
                if matches!(
                    inner.as_ref(),
                    Condition::SourceCameUnderYourControlThisTurn
                )
        )
    }

    if (is_not_source_attacked(left) && is_not_source_came_under_your_control(right))
        || (is_not_source_attacked(right) && is_not_source_came_under_your_control(left))
    {
        Some("this creature didn't attack or come under your control this turn".to_string())
    } else {
        None
    }
}

pub(crate) fn describe_source_exiled_with_counter_condition(
    left: &Condition,
    right: &Condition,
) -> Option<String> {
    fn parts<'a>(first: &'a Condition, second: &'a Condition) -> Option<(&'a CounterType, u32)> {
        if !matches!(first, Condition::SourceIsInZone(Zone::Exile)) {
            return None;
        }
        let Condition::SourceHasCounterAtLeast {
            counter_type,
            count,
            ..
        } = second
        else {
            return None;
        };
        Some((counter_type, *count))
    }

    let (counter_type, count) = parts(left, right).or_else(|| parts(right, left))?;
    if *counter_type == CounterType::Time && count >= 1 {
        return Some(condition_clause(ConditionSubject::Source("this card".to_string()), ConditionVerb::Is, "suspended"));
    }
    Some(condition_clause(
        ConditionSubject::Source("this card".to_string()),
        ConditionVerb::Is,
        &format!(
            "exiled with {} on it",
            describe_put_counter_phrase(&Value::Fixed(count as i32), *counter_type)
        ),
    ))
}

/// A player-quantity comparison in its printed possessive form: "you have
/// fewer than seven cards in hand", "that player has more cards in hand than
/// you", "they control fewer lands than you".
pub(crate) fn describe_player_quantity_comparison(
    left: &Value,
    operator: crate::effect::ValueComparisonOperator,
    right: &Value,
) -> Option<String> {
    use crate::effect::ValueComparisonOperator as Op;
    let relation = match operator {
        Op::GreaterThan => "more",
        Op::LessThan => "fewer",
        _ => return None,
    };
    match (left.unhinted(), right.unhinted()) {
        (Value::CardsInHand(player), Value::Fixed(count)) if *count >= 0 => {
            let subject = describe_player_filter(player);
            let verb = player_verb(&subject, "have", "has");
            let count = number_word(*count).unwrap_or_else(|| count.to_string());
            Some(format!("{subject} {verb} {relation} than {count} cards in hand"))
        }
        // "you have more cards in hand than each opponent" (Kitsune
        // Bonesetter): compared with the opponent holding the most cards.
        (Value::CardsInHand(player), Value::MaxCardsInHand(PlayerFilter::Opponent))
            if operator == Op::GreaterThan =>
        {
            let subject = describe_player_filter(player);
            let verb = player_verb(&subject, "have", "has");
            Some(format!("{subject} {verb} more cards in hand than each opponent"))
        }
        (Value::CardsInHand(player), Value::CardsInHand(other)) if player != other => {
            let subject = describe_player_filter(player);
            let verb = player_verb(&subject, "have", "has");
            Some(format!(
                "{subject} {verb} {relation} cards in hand than {}",
                describe_player_filter(other)
            ))
        }
        (Value::Count(filter), Value::Count(other_filter)) => {
            let player = filter.controller.as_ref()?;
            let other = other_filter.controller.as_ref()?;
            if player == other {
                return None;
            }
            let mut objects = filter.clone();
            objects.controller = None;
            let mut other_objects = other_filter.clone();
            other_objects.controller = None;
            if objects != other_objects {
                return None;
            }
            objects.zone = None;
            let subject = describe_player_filter(player);
            let verb = player_verb(&subject, "control", "controls");
            Some(format!(
                "{subject} {verb} {relation} {} than {}",
                pluralize_noun_phrase(objects.describe().without_article()),
                describe_player_filter(other)
            ))
        }
        _ => None,
    }
}

#[cfg(test)]
mod greatest_power_control_tests {
    use super::*;

    #[test]
    fn negated_player_control_preserves_dont_control_surface() {
        let condition = Condition::Not(Box::new(Condition::PlayerControls {
            player: PlayerFilter::You,
            filter: ObjectFilter::default()
                .controlled_by(PlayerFilter::You)
                .with_subtype(crate::types::Subtype::Faerie),
        }));

        assert_eq!(describe_condition(&condition), "you don't control a Faerie");
    }

    #[test]
    fn negated_control_of_a_tagged_pair_keeps_neither_singular() {
        let filter = ObjectFilter::creature()
            .controlled_by(PlayerFilter::You)
            .match_tagged(
                TagKey::from("__it__"),
                crate::filter::TaggedOpbjectRelation::IsTaggedObject,
            );
        let condition = Condition::Not(Box::new(Condition::PlayerControls {
            player: PlayerFilter::You,
            filter,
        }));

        assert_eq!(
            describe_condition(&condition),
            "you control neither creature"
        );
    }

    #[test]
    fn control_other_than_source_preserves_positive_and_negative_surfaces() {
        let mut filter = ObjectFilter::permanent_card()
            .controlled_by(PlayerFilter::You)
            .in_zone(Zone::Battlefield);
        filter.other = true;
        filter.source_surface = Some(crate::target::SourceReferenceSurface::ThisPermanentType(
            "this enchantment".to_string(),
        ));
        let positive = Condition::PlayerControls {
            player: PlayerFilter::You,
            filter: filter.clone(),
        };
        let negative = Condition::Not(Box::new(positive.clone()));
        let positive_compound = Condition::And(
            Box::new(positive.clone()),
            Box::new(Condition::PlayerCardsInHandOrMore {
                player: PlayerFilter::You,
                count: 1,
            }),
        );
        let negative_compound = Condition::And(
            Box::new(negative.clone()),
            Box::new(Condition::Not(Box::new(Condition::CardsInHandOrMore(1)))),
        );

        assert_eq!(
            describe_condition(&positive),
            "you control a permanent other than this enchantment"
        );
        assert_eq!(
            describe_condition(&negative),
            "you control no permanents other than this enchantment"
        );
        assert_eq!(
            describe_condition(&positive_compound),
            "you control a permanent other than this enchantment and have one or more cards in hand"
        );
        assert_eq!(
            describe_condition(&negative_compound),
            "you control no permanents other than this enchantment and have no cards in hand"
        );
    }

    #[test]
    fn morbid_condition_uses_singular_creature_surface() {
        assert_eq!(
            describe_condition(&Condition::CreatureDiedThisTurn),
            "a creature died this turn"
        );
    }

    #[test]
    fn independently_articled_graveyard_cards_keep_shared_location_surface() {
        let instant = Condition::PlayerControls {
            player: PlayerFilter::You,
            filter: ObjectFilter::default()
                .in_zone(Zone::Graveyard)
                .owned_by(PlayerFilter::You)
                .with_type(CardType::Instant),
        };
        let sorcery = Condition::PlayerControls {
            player: PlayerFilter::You,
            filter: ObjectFilter::default()
                .in_zone(Zone::Graveyard)
                .owned_by(PlayerFilter::You)
                .with_type(CardType::Sorcery),
        };
        assert_eq!(
            describe_condition(&Condition::And(Box::new(instant), Box::new(sorcery))),
            "an instant card and a sorcery card are in your graveyard"
        );
    }

    #[test]
    fn permanent_left_control_condition_preserves_authored_word_order() {
        for (surface, expected) in [
            (
                crate::effect::PermanentLeftBattlefieldControlSurface::LeftUnderYourControl,
                "a permanent left the battlefield under your control this turn",
            ),
            (
                crate::effect::PermanentLeftBattlefieldControlSurface::YouControlledLeft,
                "a permanent you controlled left the battlefield this turn",
            ),
        ] {
            assert_eq!(
                describe_condition(
                    &Condition::PermanentLeftBattlefieldUnderYourControlThisTurn { surface }
                ),
                expected
            );
        }
    }

    #[test]
    fn renders_control_of_every_global_greatest_power_creature() {
        let global_creatures = ObjectFilter::creature().in_zone(Zone::Battlefield);
        let mut greatest = global_creatures.clone();
        greatest.power = Some(crate::filter::Comparison::EqualExpr(Box::new(
            Value::GreatestPower(global_creatures),
        )));
        let controlled = greatest.clone().controlled_by(PlayerFilter::You);
        let condition = Condition::ValueComparison {
            left: Value::Count(controlled),
            operator: crate::effect::ValueComparisonOperator::Equal,
            right: Value::Count(greatest),
        };

        assert_eq!(
            describe_condition(&condition),
            "you control each creature on the battlefield with the greatest power"
        );
    }

    #[test]
    fn renders_control_of_a_global_greatest_power_creature() {
        let global_creatures = ObjectFilter::creature().in_zone(Zone::Battlefield);
        let mut controlled = global_creatures.clone().controlled_by(PlayerFilter::You);
        controlled.power = Some(crate::filter::Comparison::EqualExpr(Box::new(
            Value::GreatestPower(global_creatures),
        )));
        let condition = Condition::PlayerControls {
            player: PlayerFilter::You,
            filter: controlled,
        };

        assert_eq!(
            describe_condition(&condition),
            "you control a creature with the greatest power among creatures on the battlefield"
        );
    }

    #[test]
    fn another_land_threshold_uses_authored_event_surface() {
        let condition = Condition::ValueComparison {
            left: Value::LandsEnteredBattlefieldThisTurn(PlayerFilter::IteratedPlayer)
                .with_surface_hint(ValueSurfaceHint::AnotherLandEnteredThisTurn),
            operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
            right: Value::Fixed(2),
        };

        assert_eq!(
            describe_condition(&condition),
            "that player had another land enter the battlefield under their control this turn"
        );
    }

    #[test]
    fn exact_comparison_hint_distinguishes_exactly_from_equal_to() {
        let source_power = Value::PowerOf(Box::new(ChooseSpec::Source.with_surface_hint(
            crate::target::ChooseSpecSurfaceHint::SourceReference(
                crate::target::SourceReferenceSurface::ThisPermanentType("it".to_string()),
            ),
        )));
        let condition = |right| Condition::ValueComparison {
            left: source_power.clone(),
            operator: crate::effect::ValueComparisonOperator::Equal,
            right,
        };

        assert_eq!(
            describe_condition(&condition(
                Value::Fixed(20).with_surface_hint(ValueSurfaceHint::ExactComparison)
            )),
            "its power is exactly 20"
        );
        assert_eq!(
            describe_condition(&condition(Value::Fixed(20))),
            "its power is equal to 20"
        );
    }

    #[test]
    fn target_ability_marker_condition_uses_pronoun_surface() {
        let mut filter = ObjectFilter::default();
        filter.ability_markers.push("unearth".to_string());
        assert_eq!(
            describe_condition(&Condition::TargetMatches(filter)),
            "it has unearth"
        );
    }

    #[test]
    fn negated_same_tag_identity_disjunction_keeps_one_pronoun_and_copula() {
        let tag = TagKey::from("counters_0");
        let condition = Condition::Not(Box::new(Condition::Or(
            Box::new(Condition::TaggedObjectMatches(
                tag.clone(),
                ObjectFilter::default().with_type(CardType::Creature),
            )),
            Box::new(Condition::TaggedObjectMatches(
                tag,
                ObjectFilter::default().with_subtype(Subtype::Vehicle),
            )),
        )));

        assert_eq!(
            describe_condition(&condition),
            "it isn't a creature or Vehicle"
        );
    }

    #[test]
    fn attachment_state_reference_uses_present_and_last_known_pronouns() {
        let state_filter = |state: &str| {
            ObjectFilter::default().match_tagged(
                TagKey::from(state),
                crate::filter::TaggedOpbjectRelation::IsTaggedObject,
            )
        };
        let mut either = ObjectFilter::default();
        either.any_of = vec![state_filter("enchanted"), state_filter("equipped")];

        assert_eq!(
            describe_condition(&Condition::TaggedObjectMatches(
                TagKey::from("equipped"),
                either.clone(),
            )),
            "it's enchanted or equipped"
        );
        assert_eq!(
            describe_condition(&Condition::TaggedObjectMatchedLastKnown(
                TagKey::from("equipped"),
                either,
            )),
            "it was enchanted or equipped"
        );

        let present = Condition::Or(
            Box::new(Condition::TaggedObjectMatches(
                TagKey::from("equipped"),
                state_filter("enchanted"),
            )),
            Box::new(Condition::TaggedObjectMatches(
                TagKey::from("equipped"),
                state_filter("equipped"),
            )),
        );
        assert_eq!(describe_condition(&present), "it's enchanted or equipped");

        let last_known = Condition::Or(
            Box::new(Condition::TaggedObjectMatches(
                TagKey::from("equipped"),
                state_filter("enchanted"),
            )),
            Box::new(Condition::TaggedObjectMatchedLastKnown(
                TagKey::from("equipped"),
                state_filter("equipped"),
            )),
        );
        assert_eq!(
            describe_condition(&last_known),
            "it was enchanted or equipped"
        );
    }

    #[test]
    fn attachment_state_reference_rejects_changed_tag_and_extra_filter() {
        let equipped = ObjectFilter::default().match_tagged(
            TagKey::from("equipped"),
            crate::filter::TaggedOpbjectRelation::IsTaggedObject,
        );
        assert!(
            describe_condition(&Condition::TaggedObjectMatches(
                TagKey::from("enchanted"),
                equipped.clone(),
            ))
            .contains("tagged object")
        );

        let mut extra = equipped;
        extra.card_types.push(CardType::Creature);
        assert!(
            describe_condition(&Condition::TaggedObjectMatches(
                TagKey::from("equipped"),
                extra,
            ))
            .contains("tagged object")
        );
    }
    #[test]
    fn source_status_alternatives_preserve_mixed_subjects_and_conjunctions() {
        let states = Condition::Or(
            Box::new(Condition::SourceIsEnchanted),
            Box::new(Condition::Or(
                Box::new(Condition::SourceIsEquipped),
                Box::new(Condition::SourceIsTapped),
            )),
        );
        assert_eq!(
            describe_condition(&states),
            "this permanent is enchanted or equipped or tapped"
        );
        let mixed = Condition::Or(
            Box::new(Condition::SourceIsEnchanted),
            Box::new(Condition::TaggedObjectMatches(
                TagKey::from("other"),
                ObjectFilter::default(),
            )),
        );
        assert!(source_status_alternatives(&mixed).is_none());
        let conjunction = Condition::Or(
            Box::new(Condition::SourceIsEnchanted),
            Box::new(Condition::And(
                Box::new(Condition::SourceIsEquipped),
                Box::new(Condition::SourceIsTapped),
            )),
        );
        assert!(source_status_alternatives(&conjunction).is_none());
    }
}

#[cfg(test)]
mod exact_keyword_condition_tests {
    use super::*;
    #[test]
    fn exact_keyword_condition_preserves_additional_qualifiers() {
        let mut filter = ObjectFilter::default();
        filter
            .static_abilities
            .push(crate::static_abilities::StaticAbilityId::Flying);
        assert_eq!(
            describe_exact_keyword_condition("that object", &filter).as_deref(),
            Some("that object has flying")
        );
        filter.tapped = true;
        assert!(describe_exact_keyword_condition("it", &filter).is_none());
        filter.tapped = false;
        filter.card_types.push(CardType::Creature);
        assert!(describe_exact_keyword_condition("it", &filter).is_none());
        filter.card_types.clear();
        filter
            .excluded_static_abilities
            .push(crate::static_abilities::StaticAbilityId::Reach);
        assert!(describe_exact_keyword_condition("it", &filter).is_none());
    }
}

#[cfg(test)]
mod chosen_name_condition_tests {
    use super::*;
    #[test]
    fn chosen_name_condition_preserves_additional_qualifiers() {
        let mut filter = ObjectFilter::default().match_tagged(
            TagKey::from("__chosen_name__"),
            crate::filter::TaggedOpbjectRelation::SameNameAsTagged,
        );
        let tag = TagKey::from("observed_card");
        assert_eq!(
            describe_condition(&Condition::TaggedObjectMatches(tag.clone(), filter.clone())),
            "that card has the chosen name"
        );
        filter.card_types.push(CardType::Creature);
        assert_ne!(
            describe_condition(&Condition::TaggedObjectMatches(tag, filter)),
            "that card has the chosen name"
        );
    }
}

/// A comparison of an amount against zero is the presence (or absence) of the
/// event it counts: "the amount of damage dealt to this creature this turn is
/// greater than 0" is "this creature was dealt damage this turn".
fn describe_damage_presence_comparison(
    left: &Value,
    operator: crate::effect::ValueComparisonOperator,
    right: &Value,
) -> Option<String> {
    use crate::effect::ValueComparisonOperator as Op;
    let Value::Fixed(threshold) = right.unhinted() else {
        return None;
    };
    let present = match (operator, *threshold) {
        (Op::GreaterThan, 0) | (Op::GreaterThanOrEqual, 1) | (Op::NotEqual, 0) => true,
        (Op::Equal, 0) | (Op::LessThan, 1) | (Op::LessThanOrEqual, 0) => false,
        _ => return None,
    };
    match left.unhinted() {
        Value::DamageHistory(query)
            if query.reduction == ironsmith_core::DamageHistoryReduction::Total =>
        {
            let damage = match query.combat {
                Some(true) => "combat damage",
                Some(false) => "noncombat damage",
                None => "damage",
            };
            match (&query.sources, &query.recipients) {
                (
                    ironsmith_core::DamageHistorySources::Any,
                    ironsmith_core::DamageHistoryRecipients::Reference(recipient),
                ) => {
                    let recipient = describe_choose_spec(recipient);
                    Some(if present {
                        format!("{recipient} was dealt {damage} this turn")
                    } else {
                        format!("{recipient} wasn't dealt {damage} this turn")
                    })
                }
                (
                    ironsmith_core::DamageHistorySources::Reference(source),
                    ironsmith_core::DamageHistoryRecipients::Reference(recipient),
                ) => {
                    let source = describe_choose_spec(source);
                    let recipient = describe_choose_spec(recipient);
                    Some(if present {
                        format!("{source} dealt {damage} to {recipient} this turn")
                    } else {
                        format!("{source} didn't deal {damage} to {recipient} this turn")
                    })
                }
                (
                    ironsmith_core::DamageHistorySources::Reference(source),
                    ironsmith_core::DamageHistoryRecipients::Any,
                ) => {
                    let source = describe_choose_spec(source);
                    Some(if present {
                        format!("{source} dealt {damage} this turn")
                    } else {
                        format!("{source} didn't deal {damage} this turn")
                    })
                }
                // "if you were dealt damage this turn by a red instant or
                // sorcery spell" (Suffocation): any damage this turn from a
                // matching source to the player.
                (
                    ironsmith_core::DamageHistorySources::Matching(source),
                    ironsmith_core::DamageHistoryRecipients::Players(player),
                ) => {
                    let source = with_indefinite_article(source.describe().without_article());
                    let player = describe_player_filter(player);
                    let verb = match (player == "you", present) {
                        (true, true) => "were",
                        (true, false) => "weren't",
                        (false, true) => "was",
                        (false, false) => "wasn't",
                    };
                    Some(format!("{player} {verb} dealt {damage} this turn by {source}"))
                }
                _ => None,
            }
        }
        Value::NoncombatDamageDealtToPlayersThisTurn(PlayerFilter::Opponent) => Some(if present {
            "an opponent was dealt noncombat damage this turn".to_string()
        } else {
            "no opponent was dealt noncombat damage this turn".to_string()
        }),
        Value::PlayerCounters(player, CounterType::Poison) if present => {
            let player = describe_player_filter(player);
            let verb = if player == "you" { "are" } else { "is" };
            Some(format!("{player} {verb} poisoned"))
        }
        _ => None,
    }
}

/// "you control a land of each basic land type and a creature of each color"
/// (Coalition Victory): the lowered condition is a conjunction of five
/// `PlayerControls` leaves per quality, one per basic land type (Plains to
/// Forest) or per color (white to green), each over the same base filter.
fn describe_each_quality_control_condition(condition: &Condition) -> Option<String> {
    fn flatten<'a>(condition: &'a Condition, out: &mut Vec<&'a Condition>) {
        if let Condition::And(left, right) = condition {
            flatten(left, out);
            flatten(right, out);
        } else {
            out.push(condition);
        }
    }
    const BASIC_LAND_TYPES: [Subtype; 5] = [
        Subtype::Plains,
        Subtype::Island,
        Subtype::Swamp,
        Subtype::Mountain,
        Subtype::Forest,
    ];
    const COLORS: [crate::color::ColorSet; 5] = [
        crate::color::ColorSet::WHITE,
        crate::color::ColorSet::BLUE,
        crate::color::ColorSet::BLACK,
        crate::color::ColorSet::RED,
        crate::color::ColorSet::GREEN,
    ];
    if !matches!(condition, Condition::And(_, _)) {
        return None;
    }
    let mut leaves = Vec::new();
    flatten(condition, &mut leaves);
    if leaves.len() % 5 != 0 {
        return None;
    }
    let mut player = None;
    let mut items = Vec::new();
    for group in leaves.chunks(5) {
        let filters = group
            .iter()
            .map(|leaf| match leaf {
                Condition::PlayerControls { player, filter } => Some((player, filter)),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        let (group_player, first) = filters[0];
        if player.is_some_and(|existing| existing != group_player) {
            return None;
        }
        player = Some(group_player);
        let by_type = first.subtypes.as_slice() == [Subtype::Plains];
        let by_color = first.colors == Some(crate::color::ColorSet::WHITE);
        let mut base = first.clone();
        if by_type {
            base.subtypes.clear();
        } else if by_color {
            base.colors = None;
        } else {
            return None;
        }
        for (index, (leaf_player, filter)) in filters.iter().enumerate() {
            let expected = if by_type {
                base.clone().with_subtype(BASIC_LAND_TYPES[index])
            } else {
                base.clone().with_colors(COLORS[index])
            };
            if *leaf_player != group_player || **filter != expected {
                return None;
            }
        }
        let mut noun = base.clone();
        noun.controller = None;
        let noun = noun.description();
        let quality = if by_type { "basic land type" } else { "color" };
        items.push(format!(
            "{} of each {quality}",
            with_indefinite_article(strip_leading_article(&noun))
        ));
    }
    let player = player?;
    Some(format!(
        "{} {} {}",
        describe_player_filter(player),
        if matches!(player, PlayerFilter::You) { "control" } else { "controls" },
        join_with_and(&items)
    ))
}

/// Negate a single-clause self-state condition ("this creature is prepared",
/// "this permanent has dealt damage") into its direct negative form ("this
/// creature isn't prepared", "this permanent hasn't dealt damage") instead of
/// the "it isn't the case that ..." scaffold. Only a clause about the source
/// itself or about "it" qualifies; any other condition keeps the scaffold
/// because its negation scope differs.
/// What a player did with a card they returned to their hand by the prior
/// effect, without the player ("returned a Squirrel card to your hand this
/// way").
fn describe_returned_to_hand_this_way_predicate(
    player: &PlayerFilter,
    filter: &ObjectFilter,
) -> String {
    let mut returned_filter = filter.clone();
    returned_filter.set_prior_effect_action_surface(None);
    let object = describe_nonbattlefield_card_filter_without_zone(&returned_filter, Zone::Hand);
    format!(
        "returned {} to {} hand this way",
        with_indefinite_article(&object),
        describe_possessive_player_filter(player),
    )
}

fn negate_self_state_condition(inner: &Condition) -> String {
    let (positive, clause) = describe_condition_clause(inner);
    match clause {
        Some(
            clause @ ConditionClause {
                subject: ConditionSubject::Source(_),
                verb:
                    ConditionVerb::Is
                    | ConditionVerb::Was
                    | ConditionVerb::Has
                    | ConditionVerb::HasDone,
                ..
            },
        )
        | Some(
            clause @ ConditionClause {
                subject: ConditionSubject::It,
                verb: ConditionVerb::Was | ConditionVerb::Has | ConditionVerb::HasDone,
                ..
            },
        ) => clause.negated_text(),
        _ => format!("it isn't the case that {positive}"),
    }
}

#[cfg(test)]
mod whole_game_movement_condition_tests {
    use super::*;
    #[test]
    fn whole_game_zone_history_keeps_its_window_and_comparison_in_the_full_renderer() {
        let query=ironsmith_core::TurnHistoryCount::MovedZonesEver {
            filter:ObjectFilter::creature(),from:Some(Zone::Graveyard),to:Some(Zone::Hand),
        };
        for (operator,threshold) in [
            (crate::effect::ValueComparisonOperator::GreaterThan,0),
            (crate::effect::ValueComparisonOperator::GreaterThanOrEqual,3),
        ] {
            assert!(describe_turn_history_value_comparison_prose(&query,operator,&Value::Fixed(threshold)).is_none());
            let condition=Condition::ValueComparison {
                left:Value::TurnHistoryCount(query.clone()),operator,right:Value::Fixed(threshold),
            };
            let rendered=describe_condition(&condition);
            assert!(rendered.contains("during this game"),"{rendered}");
            assert!(rendered.contains("graveyard")&&rendered.contains("hand"),"{rendered}");
            assert!(!rendered.contains("this turn"),"{rendered}");
            assert!(rendered.contains(&threshold.to_string()),"{rendered}");
        }
    }
}

/// Audit reading of a disjunction of `PlayerPlayedCardFromZoneThisTurn`
/// checks for one player covering every zone except the hand.
fn describe_played_from_anywhere_but_hand_audit(condition: &Condition) -> Option<String> {
    fn collect(condition: &Condition, out: &mut Vec<(PlayerFilter, Zone)>) -> bool {
        match condition {
            Condition::Or(left, right) => collect(left, out) && collect(right, out),
            Condition::TurnHistory(
                ironsmith_core::TurnHistoryCondition::PlayerPlayedCardFromZoneThisTurn { player, zone },
            ) => {
                out.push((player.clone(), *zone));
                true
            }
            _ => false,
        }
    }
    let mut played = Vec::new();
    if !collect(condition, &mut played) {
        return None;
    }
    let (player, _) = played.first()?.clone();
    if played.iter().any(|(other, zone)| *other != player || *zone == Zone::Hand) {
        return None;
    }
    let required = [
        Zone::Library, Zone::Battlefield, Zone::Graveyard, Zone::Stack, Zone::Exile, Zone::Command,
    ];
    if !required.iter().all(|zone| played.iter().any(|(_, played_zone)| played_zone == zone)) {
        return None;
    }
    let subject = if player == PlayerFilter::You {
        "you've".to_string()
    } else {
        format!("{} has", describe_player_filter(&player))
    };
    Some(format!("{subject} played a land or cast a spell this turn from anywhere other than your hand"))
}

/// "you control a permanent of each color" (Spirit of Resistance), "you
/// control a land of each basic land type and a creature of each color"
/// (Coalition Victory): a conjunction of "you control <X>" requirements that
/// splits into complete groups, five single-color filters over one shared
/// base (one card type or none), or five lands of the five basic land types.
fn describe_controls_permanent_of_each_color(condition: &Condition) -> Option<String> {
    fn flatten<'a>(condition: &'a Condition, out: &mut Vec<&'a Condition>) {
        match condition {
            Condition::And(left, right) => {
                flatten(left, out);
                flatten(right, out);
            }
            other => out.push(other),
        }
    }
    enum Group {
        BasicLandTypes(ObjectFilter, Vec<Subtype>),
        Colors(ObjectFilter, crate::color::ColorSet),
    }
    if !matches!(condition, Condition::And(..)) {
        return None;
    }
    let mut parts = Vec::new();
    flatten(condition, &mut parts);
    let mut groups: Vec<Group> = Vec::new();
    for part in parts {
        let Condition::PlayerControls { player: PlayerFilter::You, filter } = part else {
            return None;
        };
        if filter.colors.is_none()
            && filter.card_types == [crate::types::CardType::Land]
            && let [subtype] = filter.subtypes.as_slice()
            && subtype.is_basic_land_type()
        {
            let mut rest = filter.clone();
            rest.subtypes.clear();
            match groups.iter_mut().find_map(|group| match group {
                Group::BasicLandTypes(known, seen) if *known == rest => Some(seen),
                _ => None,
            }) {
                Some(seen) if seen.contains(subtype) => return None,
                Some(seen) => seen.push(*subtype),
                None => groups.push(Group::BasicLandTypes(rest, vec![*subtype])),
            }
            continue;
        }
        let color = filter.colors?;
        if color.count() != 1 || !filter.subtypes.is_empty() || filter.card_types.len() > 1 {
            return None;
        }
        let mut base = filter.clone();
        base.colors = None;
        match groups.iter_mut().find_map(|group| match group {
            Group::Colors(known, seen) if *known == base => Some(seen),
            _ => None,
        }) {
            Some(seen) if seen.intersection(color).count() != 0 => return None,
            Some(seen) => *seen = seen.union(color),
            None => groups.push(Group::Colors(base, color)),
        }
    }
    let mut phrases = Vec::with_capacity(groups.len());
    for group in &groups {
        match group {
            Group::BasicLandTypes(_, seen) if seen.len() == 5 => {
                phrases.push("a land of each basic land type".to_string());
            }
            Group::Colors(base, seen) if seen.count() == 5 => {
                let noun = match base.card_types.as_slice() {
                    [] => "permanent".to_string(),
                    [card_type] => card_type.name().to_string(),
                    _ => return None,
                };
                phrases.push(format!("{} of each color", with_indefinite_article(&noun)));
            }
            _ => return None,
        }
    }
    Some(format!("you control {}", join_with_and(&phrases)))
}

/// "if you've done all four this turn" (Avatar Aang): the parser restates the
/// authored "all <N>" anaphor as one performed-this-turn check per listed
/// keyword action and marks each threshold `AllListedActionsDone`.
fn describe_all_listed_actions_done_condition(condition: &Condition) -> Option<String> {
    fn leaves(condition: &Condition, count: &mut u32) -> bool {
        match condition {
            Condition::And(left, right) => leaves(left, count) && leaves(right, count),
            Condition::ValueComparison {
                left,
                operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                right,
            } if matches!(right.unhinted(), Value::Fixed(1))
                && right.has_surface_hint(ironsmith_core::ValueSurfaceHint::AllListedActionsDone)
                && matches!(
                    left.unhinted(),
                    Value::TurnHistoryCount(
                        ironsmith_core::TurnHistoryCount::KeywordActionsPerformed {
                            player: PlayerFilter::You,
                            actions,
                        }
                    ) if actions.len() == 1
                ) =>
            {
                *count += 1;
                true
            }
            _ => false,
        }
    }
    let mut count = 0;
    if !leaves(condition, &mut count) || count < 2 {
        return None;
    }
    let word = small_number_word(count)?;
    Some(format!("you've done all {word} this turn"))
}

thread_local! {
    /// Set by [`with_entering_source_as_it`].
    static ENTERING_SOURCE_AS_IT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the source is the permanent an "As ... enters" clause names, so
/// its spell history reads "it" ("if it was kicked").
pub(crate) fn entering_source_reads_as_it() -> bool {
    ENTERING_SOURCE_AS_IT.with(std::cell::Cell::get)
}

/// Run `render` as the body of an "As <source> enters" clause.
pub(crate) fn with_entering_source_as_it<R>(render: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            ENTERING_SOURCE_AS_IT.with(|cell| cell.set(self.0));
        }
    }
    let _restore = Restore(ENTERING_SOURCE_AS_IT.with(|cell| cell.replace(true)));
    render()
}
