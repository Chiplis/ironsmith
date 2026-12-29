use super::*;

pub(crate) fn title_case_card_name_fragment(name: &str) -> String {
    let small_words = [
        "a", "an", "and", "as", "at", "but", "by", "for", "from", "in", "of", "or", "the", "to",
        "with",
    ];
    name.split_whitespace()
        .enumerate()
        .map(|(idx, word)| {
            word.split('-')
                .enumerate()
                .map(|(part_idx, part)| {
                    if (idx > 0 || part_idx > 0) && small_words.contains(&part) {
                        return part.to_string();
                    }
                    let mut chars = part.chars();
                    match chars.next() {
                        Some(first) => {
                            let mut out = first.to_ascii_uppercase().to_string();
                            out.push_str(chars.as_str());
                            out
                        }
                        None => String::new(),
                    }
                })
                .collect::<Vec<_>>()
                .join("-")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn party_size_multiplier(value: &Value) -> Option<(PlayerFilter, i32)> {
    match value {
        Value::PartySize(filter) => Some((filter.clone(), 1)),
        Value::SurfaceHinted { value, .. } => party_size_multiplier(value),
        Value::Scaled(value, factor) => {
            let (filter, mult) = party_size_multiplier(value)?;
            Some((filter, mult * factor))
        }
        Value::Add(left, right) => {
            let (left_filter, left_mult) = party_size_multiplier(left)?;
            let (right_filter, right_mult) = party_size_multiplier(right)?;
            if left_filter == right_filter {
                Some((left_filter, left_mult + right_mult))
            } else {
                None
            }
        }
        _ => None,
    }
}

pub(crate) fn describe_party_size_for_each_basis(value: &Value) -> Option<(i32, String)> {
    let (filter, multiplier) = party_size_multiplier(value)?;
    Some((
        multiplier,
        format!(
            "creature in {} party",
            describe_possessive_player_filter(&filter)
        ),
    ))
}

pub(crate) fn describe_counter_for_each_basis(value: &Value) -> Option<(i32, String)> {
    match value {
        Value::SurfaceHinted { value, .. } => describe_counter_for_each_basis(value),
        Value::Scaled(value, multiplier) => {
            let (inner_multiplier, basis) = describe_counter_for_each_basis(value)?;
            Some((inner_multiplier * *multiplier, basis))
        }
        Value::CountersOnSource(counter_type) => Some((
            1,
            format!("{} counter on {}", counter_type.description(), ironsmith_core::filter_model::this_src()),
        )),
        Value::CountersOn(spec, Some(counter_type)) => Some((
            1,
            format!(
                "{} counter on {}",
                counter_type.description(),
                describe_counter_holder(spec)
            ),
        )),
        Value::CountersOn(spec, None) => {
            Some((1, format!("counter on {}", describe_counter_holder(spec))))
        }
        _ => None,
    }
}

pub(crate) fn spells_cast_this_turn_multiplier(value: &Value) -> Option<(PlayerFilter, i32)> {
    match value {
        Value::SpellsCastThisTurn(filter) => Some((filter.clone(), 1)),
        Value::Scaled(value, factor) => {
            let (filter, mult) = spells_cast_this_turn_multiplier(value)?;
            Some((filter, mult * factor))
        }
        Value::Add(left, right) => {
            let (left_filter, left_mult) = spells_cast_this_turn_multiplier(left)?;
            let (right_filter, right_mult) = spells_cast_this_turn_multiplier(right)?;
            if left_filter == right_filter {
                Some((left_filter, left_mult + right_mult))
            } else {
                None
            }
        }
        _ => None,
    }
}

pub(crate) fn describe_spells_cast_this_turn_each(filter: &PlayerFilter) -> String {
    match filter {
        PlayerFilter::You => "spell you've cast this turn".to_string(),
        PlayerFilter::Opponent => "spell an opponent has cast this turn".to_string(),
        PlayerFilter::Any => "spell cast this turn".to_string(),
        other => format!(
            "spell cast this turn by {}",
            strip_leading_article(&describe_player_filter(other))
        ),
    }
}

pub(crate) fn describe_signed_value(value: &Value) -> String {
    if value.has_surface_hint(ValueSurfaceHint::WhereXIs) {
        return "+X".to_string();
    }
    match value {
        Value::Fixed(n) if *n >= 0 => format!("+{n}"),
        Value::Scaled(value, factor) if *factor > 0 => {
            format!(
                "+{}",
                describe_value(&Value::Scaled(value.clone(), *factor))
            )
        }
        Value::X => "+X".to_string(),
        Value::XTimes(factor) if *factor > 0 => {
            if *factor == 1 {
                "+X".to_string()
            } else {
                format!("+{factor}*X")
            }
        }
        Value::EffectValue(_) => "+X".to_string(),
        Value::EffectValueOffset(_, offset) if *offset == 0 => "+X".to_string(),
        Value::EffectValueOffset(_, offset) if *offset > 0 => format!("+X plus {offset}"),
        Value::EffectValueOffset(_, offset) => format!("+X minus {}", -offset),
        Value::Fixed(n) => n.to_string(),
        _ => describe_value(value),
    }
}

pub(crate) fn describe_toughness_delta_with_power_context(
    power: &Value,
    toughness: &Value,
) -> String {
    if matches!(power, Value::Fixed(n) if *n < 0) && matches!(toughness, Value::Fixed(0)) {
        "-0".to_string()
    } else {
        describe_signed_value(toughness)
    }
}

fn describe_power_delta_with_toughness_context(power: &Value, toughness: &Value) -> String {
    if matches!(power.unhinted(), Value::Fixed(0))
        && matches!(toughness.unhinted(), Value::Fixed(n) | Value::XTimes(n) if *n < 0)
    {
        "-0".to_string()
    } else {
        describe_signed_value(power)
    }
}

fn is_exactly_one_choice(count: &ChoiceCount) -> bool {
    count.min == 1 && count.max == Some(1) && !count.dynamic_x
}

fn canonical_target_payload(spec: &ChooseSpec) -> Option<&ChooseSpec> {
    match spec.unhinted() {
        ChooseSpec::Target(inner) => canonical_target_payload(inner),
        ChooseSpec::WithCount(inner, count) | ChooseSpec::WithCountValue(inner, count, _)
            if is_exactly_one_choice(count) =>
        {
            canonical_target_payload(inner)
        }
        ChooseSpec::WithCount(_, _) | ChooseSpec::WithCountValue(_, _, _) => None,
        inner => Some(inner),
    }
}

fn canonical_sole_target_inner(spec: &ChooseSpec) -> Option<&ChooseSpec> {
    match spec.unhinted() {
        ChooseSpec::Target(inner) => canonical_target_payload(inner),
        ChooseSpec::WithCount(inner, count) | ChooseSpec::WithCountValue(inner, count, _)
            if is_exactly_one_choice(count) && inner.is_target() =>
        {
            canonical_sole_target_inner(inner)
        }
        _ => None,
    }
}

/// Render a characteristic as an anaphora only when the value carries the
/// canonical unqualified object-target reference and the surrounding action
/// has exactly one object target. A constrained value target remains explicit:
/// it can denote a different target even when its filter resembles the action's
/// target filter.
pub(crate) fn describe_value_for_same_sole_target(
    value: &Value,
    enclosing_target: &ChooseSpec,
) -> Option<String> {
    if !matches!(
        canonical_sole_target_inner(enclosing_target)?,
        ChooseSpec::Object(_)
    ) {
        return None;
    }

    let (value_target, characteristic) = match value.unhinted() {
        Value::PowerOf(spec) => (spec.as_ref(), "power"),
        Value::ToughnessOf(spec) => (spec.as_ref(), "toughness"),
        Value::ManaValueOf(spec) => (spec.as_ref(), "mana value"),
        _ => return None,
    };
    let ChooseSpec::Object(filter) = canonical_sole_target_inner(value_target)? else {
        return None;
    };
    if filter != &ObjectFilter::default() {
        return None;
    }

    Some(format!("its {characteristic}"))
}

pub(crate) fn describe_value_with_enclosing_target(
    value: &Value,
    enclosing_target: Option<&ChooseSpec>,
) -> String {
    if let Some(target) = enclosing_target
        && let Some(surface) = describe_target_creature_controller_hand_count(value, target)
    {
        return surface;
    }
    enclosing_target
        .and_then(|target| describe_value_for_same_sole_target(value, target))
        .unwrap_or_else(|| describe_value(value))
}

/// Keep the creature antecedent explicit for the exact relative hand count
/// used by effects such as "7 minus the number of cards in that creature's
/// controller's hand." The controller relation is executable; this only
/// chooses the unambiguous authored surface when the surrounding action has
/// one target creature.
fn describe_target_creature_controller_hand_count(
    value: &Value,
    enclosing_target: &ChooseSpec,
) -> Option<String> {
    if let Value::Add(left, right) = value.unhinted()
        && let Value::Fixed(fixed) = left.unhinted()
        && let Value::Scaled(subtracted, -1) = right.unhinted()
        && let Some(count) =
            describe_target_creature_controller_hand_count(subtracted, enclosing_target)
    {
        return Some(format!("{fixed} minus {count}"));
    }
    let Value::Count(counted) = value.unhinted() else {
        return None;
    };
    let ChooseSpec::Object(target) = canonical_sole_target_inner(enclosing_target)? else {
        return None;
    };

    let mut plain_target = target.clone();
    if plain_target.zone != Some(Zone::Battlefield)
        || plain_target.card_types.as_slice() != [CardType::Creature]
    {
        return None;
    }
    plain_target.zone = None;
    plain_target.card_types.clear();
    plain_target.set_explicit_card_noun(false);
    plain_target.set_explicit_card_type_noun(None);
    if plain_target != ObjectFilter::default() {
        return None;
    }

    if counted.zone != Some(Zone::Hand)
        || counted.owner != Some(PlayerFilter::ControllerOf(crate::filter::ObjectRef::Target))
    {
        return None;
    }
    let mut plain_count = counted.clone();
    plain_count.zone = None;
    plain_count.owner = None;
    plain_count.set_explicit_card_noun(false);
    plain_count.set_explicit_card_type_noun(None);
    if plain_count != ObjectFilter::default() {
        return None;
    }

    Some("the number of cards in that creature's controller's hand".to_string())
}

#[cfg(test)]
mod target_creature_controller_hand_count_tests {
    use super::*;

    #[test]
    fn exact_relative_hand_count_keeps_the_creature_antecedent() {
        let target = ChooseSpec::target(ChooseSpec::Object(
            ObjectFilter::creature().in_zone(Zone::Battlefield),
        ));
        let count = Value::Count(
            ObjectFilter::default()
                .in_zone(Zone::Hand)
                .owned_by(PlayerFilter::ControllerOf(crate::filter::ObjectRef::Target)),
        );
        assert_eq!(
            describe_value_with_enclosing_target(&count, Some(&target)),
            "the number of cards in that creature's controller's hand"
        );
        let difference = Value::Add(
            Box::new(Value::Fixed(7)),
            Box::new(Value::Scaled(Box::new(count.clone()), -1)),
        );
        assert_eq!(
            describe_value_with_enclosing_target(&difference, Some(&target)),
            "7 minus the number of cards in that creature's controller's hand"
        );

        let permanent = ChooseSpec::target(ChooseSpec::Object(
            ObjectFilter::permanent().in_zone(Zone::Battlefield),
        ));
        assert_ne!(
            describe_value_with_enclosing_target(&count, Some(&permanent)),
            "the number of cards in that creature's controller's hand",
            "a noncreature target must retain the generic relationship surface"
        );

        let your_hand = Value::Count(
            ObjectFilter::default()
                .in_zone(Zone::Hand)
                .owned_by(PlayerFilter::You),
        );
        assert_ne!(
            describe_value_with_enclosing_target(&your_hand, Some(&target)),
            "the number of cards in that creature's controller's hand",
            "a different owner relation must not inherit the target-creature surface"
        );
    }
}

pub(crate) fn possessive_runtime_pt_target(target: &str) -> String {
    let target = target.trim().to_string();
    match target.as_str() {
        "it" => "its".to_string(),
        "they" | "them" => "their".to_string(),
        _ => format!("{target}'s"),
    }
}

pub(crate) fn normalized_runtime_pt_subject(text: &str) -> String {
    let lower = lowercase_first(text.trim());
    let stripped = strip_leading_article(&lower).trim();
    stripped
        .trim_end_matches('\'')
        .to_ascii_lowercase()
}

pub(crate) fn runtime_pt_subjects_match(left: &str, right: &str) -> bool {
    let left = normalized_runtime_pt_subject(left);
    let right = normalized_runtime_pt_subject(right);
    left == right
}

pub(crate) fn dynamic_runtime_pt_axis_subject_multiplier(
    value: &Value,
    power_axis: bool,
) -> Option<(String, i32)> {
    match value.unhinted() {
        Value::SourcePower if power_axis => Some((ironsmith_core::filter_model::this_src().to_string(), 1)),
        Value::SourceToughness if !power_axis => Some((ironsmith_core::filter_model::this_src().to_string(), 1)),
        Value::PowerOf(spec) if power_axis => Some((describe_choose_spec(spec), 1)),
        Value::ToughnessOf(spec) if !power_axis => Some((describe_choose_spec(spec), 1)),
        Value::Scaled(inner, multiplier) if *multiplier > 0 => {
            dynamic_runtime_pt_axis_subject_multiplier(inner, power_axis)
                .map(|(subject, base)| (subject, base * *multiplier))
        }
        _ => None,
    }
}

pub(crate) fn describe_dynamic_runtime_pt_scale_action(
    target: &str,
    plural_target: bool,
    power: &Value,
    toughness: &Value,
    duration: &dyn Fn() -> String,
) -> Option<String> {
    if plural_target
        || power.has_surface_hint(ValueSurfaceHint::WhereXIs)
        || toughness.has_surface_hint(ValueSurfaceHint::WhereXIs)
    {
        return None;
    }

    let power_scale = dynamic_runtime_pt_axis_subject_multiplier(power, true);
    let toughness_scale = dynamic_runtime_pt_axis_subject_multiplier(toughness, false);
    let (subject, multiplier, stat) = match (power_scale, toughness_scale) {
        (Some((power_subject, power_multiplier)), None)
            if matches!(toughness.unhinted(), Value::Fixed(0)) =>
        {
            (power_subject, power_multiplier, "power")
        }
        (None, Some((toughness_subject, toughness_multiplier)))
            if matches!(power.unhinted(), Value::Fixed(0)) =>
        {
            (toughness_subject, toughness_multiplier, "toughness")
        }
        (
            Some((power_subject, power_multiplier)),
            Some((toughness_subject, toughness_multiplier)),
        ) if power_multiplier == toughness_multiplier
            && runtime_pt_subjects_match(&power_subject, &toughness_subject) =>
        {
            (power_subject, power_multiplier, "power and toughness")
        }
        _ => return None,
    };
    if !runtime_pt_subjects_match(&subject, target) {
        return None;
    }

    let verb = match multiplier + 1 {
        2 => "Double",
        3 => "Triple",
        _ => return None,
    };
    Some(format!(
        "{verb} {} {stat}{}",
        possessive_runtime_pt_target(target),
        duration(),
    ))
}

#[cfg(test)]
pub(crate) fn describe_dynamic_runtime_pt_with_where_x(
    target: &str,
    plural_target: bool,
    target_spec: Option<&ChooseSpec>,
    power: &Value,
    toughness: &Value,
    until: &Until,
) -> Option<String> {
    describe_dynamic_runtime_pt_clause(
        target,
        &RuntimePtClauseParts {
            subject: &|| format!("{target} "),
            duration: &|duration| duration,
            where_x: &|where_x| where_x,
            inline_duration: &|duration| duration,
        },
        plural_target,
        target_spec,
        power,
        toughness,
        until,
    )
}

/// The parts of a dynamic power/toughness clause that its renderer hands to
/// the effect's composer instead of printing them unconditionally.
pub(crate) struct RuntimePtClauseParts<'a> {
    /// The subject that opens the clause, with the space that separates it
    /// from the verb.
    pub(crate) subject: &'a dyn Fn() -> String,
    /// The duration as it would print after the predicate (" until end of
    /// turn"); returns what the clause prints in its place.
    pub(crate) duration: &'a dyn Fn(String) -> String,
    /// The where-X definition as it would print (", where X is ...");
    /// returns what the clause prints in its place.
    pub(crate) where_x: &'a dyn Fn(String) -> String,
    /// A duration the predicate reads on past (" until end of turn" in
    /// "gets +1/+0 until end of turn for each ..."); returns what the clause
    /// prints in its place.
    pub(crate) inline_duration: &'a dyn Fn(String) -> String,
}

/// [`describe_dynamic_runtime_pt_with_where_x`] with the sentence's subject,
/// duration and where-X definition as typed parts: `parts` supplies each one
/// where the clause prints it, so a renderer that knows the effect can hand
/// them to a composer through [`clause_leading_part`] and [`clause_tail`]
/// instead of printing them. A clause that opens with another part ("Until
/// end of turn, ...", "For each ..., ...") prints `target` itself.
pub(crate) fn describe_dynamic_runtime_pt_clause(
    target: &str,
    parts: &RuntimePtClauseParts<'_>,
    plural_target: bool,
    target_spec: Option<&ChooseSpec>,
    power: &Value,
    toughness: &Value,
    until: &Until,
) -> Option<String> {
    if let Some(text) = describe_unhinted_matching_count_pt_for_each_clause(
        target,
        parts,
        plural_target,
        power,
        toughness,
        until,
    ) {
        return Some(text);
    }

    if matches!(until, Until::Forever) {
        return None;
    }
    let until_text = describe_until(until);
    if until_text.is_empty() {
        return None;
    }
    let subject = parts.subject;
    let duration = || (parts.duration)(format!(" {until_text}"));
    let where_x = |basis: &str| (parts.where_x)(format!(", where X is {basis}"));

    if matches!(toughness.unhinted(), Value::Fixed(0))
        && let Some(multiplier) = counters_removed_this_way_multiplier(power)
        && multiplier > 0
    {
        fn contains_surface_hint(value: &Value, hint: ValueSurfaceHint) -> bool {
            if value.has_surface_hint(hint) {
                return true;
            }
            match value {
                Value::SurfaceHinted { value, .. }
                | Value::Scaled(value, _)
                | Value::DividedRoundedDown(value, _)
                | Value::HalfRoundedDown(value) => contains_surface_hint(value, hint),
                Value::Add(left, right) | Value::Min(left, right) => {
                    contains_surface_hint(left, hint) || contains_surface_hint(right, hint)
                }
                _ => false,
            }
        }
        let gets = if plural_target { "get" } else { "gets" };
        let result_reference = if contains_surface_hint(power, ValueSurfaceHint::CountersRemoved) {
            "counter removed"
        } else {
            "counter removed this way"
        };
        return Some(format!(
            "For each {result_reference}, {target} {gets} +{multiplier}/+0{}",
            duration()
        ));
    }

    let for_each_axis = |value: &Value| -> Option<(Value, i32)> {
        if !value.has_surface_hint(ValueSurfaceHint::ForEach) {
            return None;
        }
        match value.unhinted() {
            Value::Scaled(inner, multiplier) => Some((inner.as_ref().clone(), *multiplier)),
            _ => Some((
                value
                    .clone()
                    .without_surface_hint(ValueSurfaceHint::ForEach),
                1,
            )),
        }
    };
    let power_for_each = for_each_axis(power);
    let toughness_for_each = for_each_axis(toughness);
    let dynamic_for_each = match (power_for_each, toughness_for_each) {
        (Some((power_basis, power_per)), Some((toughness_basis, toughness_per)))
            if power_basis == toughness_basis =>
        {
            Some((power_basis, power_per, toughness_per))
        }
        (Some((basis, power_per)), None) if matches!(toughness.unhinted(), Value::Fixed(0)) => {
            Some((basis, power_per, 0))
        }
        (None, Some((basis, toughness_per))) if matches!(power.unhinted(), Value::Fixed(0)) => {
            Some((basis, 0, toughness_per))
        }
        _ => None,
    };
    if let Some((basis, power_per, toughness_per)) = dynamic_for_each
        && let Some(each_text) = describe_create_for_each_count(&basis)
    {
        let gets = if plural_target { "get" } else { "gets" };
        let additional = if power
            .has_surface_hint(ValueSurfaceHint::AdditionalPowerToughnessModifier)
            || toughness.has_surface_hint(ValueSurfaceHint::AdditionalPowerToughnessModifier)
        {
            "an additional "
        } else {
            ""
        };
        return Some(format!(
            "{subject}{gets} {additional}{}/{}{duration} for each {each_text}",
            describe_signed_i32(power_per),
            describe_signed_i32(toughness_per),
            subject = subject(),
            duration = (parts.inline_duration)(format!(" {until_text}"))));
    }

    if let Some(text) = describe_dynamic_runtime_pt_scale_action(
        target,
        plural_target,
        power,
        toughness,
        &duration,
    ) {
        return Some(text);
    }

    let power_text = describe_explicit_where_x_surface(power)
        .map(str::to_string)
        .unwrap_or_else(|| describe_value_with_enclosing_target(power, target_spec));
    let toughness_text = describe_explicit_where_x_surface(toughness)
        .map(str::to_string)
        .unwrap_or_else(|| describe_value_with_enclosing_target(toughness, target_spec));
    let gets = if plural_target { "get" } else { "gets" };

    let power_is_variable = !matches!(power, Value::Fixed(_));
    let toughness_is_variable = !matches!(toughness, Value::Fixed(_));

    if let Some(for_each_text) = describe_basic_land_type_pt_for_each(power, toughness) {
        return Some(format!("{subject}{gets} {for_each_text}{duration}", subject = subject(), duration = duration()));
    }

    if matches!((power, toughness), (Value::X, Value::X)) {
        return Some(format!("{subject}{gets} +X/+X{duration}", subject = subject(), duration = duration()));
    }
    if matches!((power, toughness), (Value::XTimes(-1), Value::XTimes(-1))) {
        return Some(format!("{subject}{gets} -X/-X{duration}", subject = subject(), duration = duration()));
    }
    // An X-scaled delta beside a literal reads directly: "-0/-X", "+X/+0".
    // An earlier effect's result ("pay {X}", "tap X untapped Myr") is the X
    // itself, so it reads the same way with no where-clause.
    let direct = |value: &Value| {
        matches!(
            value,
            Value::Fixed(_)
                | Value::X
                | Value::XTimes(_)
                | Value::EffectValue(_)
                | Value::EffectValueOffset(_, 0)
        )
    };
    if direct(power) && direct(toughness) && (power_is_variable || toughness_is_variable) {
        return Some(format!(
            "{subject}{gets} {}/{}{duration}",
            describe_power_delta_with_toughness_context(power, toughness),
            describe_toughness_delta_with_power_context(power, toughness), subject = subject(), duration = duration()));
    }
    let negative_where_x_basis = |value: &Value| -> Option<String> {
        // An absolute difference is built as a negated minimum but never
        // reads as a negative amount.
        if value.has_surface_hint(ValueSurfaceHint::Difference) {
            return None;
        }
        let Value::Scaled(inner, multiplier) = value.unhinted() else {
            return None;
        };
        if *multiplier >= 0 {
            return None;
        }
        let magnitude = multiplier.checked_abs()?;
        if magnitude == 0 {
            return None;
        }
        let basis = if magnitude == 1 {
            inner.as_ref().clone()
        } else {
            Value::Scaled(inner.clone(), magnitude)
        };
        Some(
            describe_explicit_where_x_surface(&basis)
                .map(str::to_string)
                .unwrap_or_else(|| describe_value_with_enclosing_target(&basis, target_spec)),
        )
    };
    let negative_power_basis = negative_where_x_basis(power);
    let negative_toughness_basis = negative_where_x_basis(toughness);
    if let (Some(power_basis), Some(toughness_basis)) =
        (&negative_power_basis, &negative_toughness_basis)
        && power_basis == toughness_basis
    {
        return Some(format!(
            "{subject}{gets} -X/-X{duration}{where_x}", subject = subject(), duration = duration(), where_x = where_x(&power_basis)));
    }
    if let Some(power_basis) = &negative_power_basis
        && matches!(toughness.unhinted(), Value::Fixed(0))
    {
        return Some(format!(
            "{subject}{gets} -X/-0{duration}{where_x}", subject = subject(), duration = duration(), where_x = where_x(&power_basis)));
    }
    if let Some(toughness_basis) = &negative_toughness_basis
        && matches!(power.unhinted(), Value::Fixed(0))
    {
        return Some(format!(
            "{subject}{gets} -0/-X{duration}{where_x}", subject = subject(), duration = duration(), where_x = where_x(&toughness_basis)));
    }
    if let Some(power_basis) = &negative_power_basis
        && negative_toughness_basis.is_none()
        && toughness_is_variable
        && toughness_text == power_basis.as_str()
    {
        return Some(format!(
            "{subject}{gets} -X/+X{duration}{where_x}", subject = subject(), duration = duration(), where_x = where_x(&power_basis)));
    }
    if let Some(toughness_basis) = &negative_toughness_basis
        && negative_power_basis.is_none()
        && power_is_variable
        && power_text == toughness_basis.as_str()
    {
        return Some(format!(
            "{subject}{gets} +X/-X{duration}{where_x}", subject = subject(), duration = duration(), where_x = where_x(&toughness_basis)));
    }
    if power_is_variable && toughness_is_variable && power_text == toughness_text {
        // "Each creature gets twice -X/-X until end of turn" (Nuclear
        // Fallout): a doubled negative X modifier keeps its printed form.
        if power_text == "twice -X" {
            return Some(format!("{subject}{gets} twice -X/-X{duration}", subject = subject(), duration = duration()));
        }
        return Some(format!(
            "{subject}{gets} +X/+X{duration}{where_x}", subject = subject(), duration = duration(), where_x = where_x(&power_text)));
    }
    if power_is_variable && matches!(toughness, Value::Fixed(0)) {
        return Some(format!(
            "{subject}{gets} +X/+0{duration}{where_x}", subject = subject(), duration = duration(), where_x = where_x(&power_text)));
    }
    if toughness_is_variable && matches!(power, Value::Fixed(0)) {
        return Some(format!(
            "{subject}{gets} +0/+X{duration}{where_x}", subject = subject(), duration = duration(), where_x = where_x(&toughness_text)));
    }
    // "gets +X/+Y until end of turn, where X is the exiled creature card's
    // power and Y is its toughness" (Bioplasm): one object's two stats.
    if let (Value::PowerOf(power_spec), Value::ToughnessOf(toughness_spec)) =
        (power.unhinted(), toughness.unhinted())
        && power_spec.unhinted() == toughness_spec.unhinted()
        && negative_power_basis.is_none()
        && negative_toughness_basis.is_none()
    {
        return Some(format!(
            "{subject}{gets} +X/+Y{duration}{where_x}", subject = subject(), duration = duration(), where_x = where_x(&format!("{power_text} and Y is its toughness"))));
    }

    None
}

#[cfg(test)]
fn describe_unhinted_matching_count_pt_for_each(
    target: &str,
    plural_target: bool,
    power: &Value,
    toughness: &Value,
    until: &Until,
) -> Option<String> {
    describe_unhinted_matching_count_pt_for_each_clause(
        target,
        &RuntimePtClauseParts {
            subject: &|| format!("{target} "),
            duration: &|duration| duration,
            where_x: &|where_x| where_x,
            inline_duration: &|duration| duration,
        },
        plural_target,
        power,
        toughness,
        until,
    )
}

/// "<subject> gets +1/+1 for each <counted objects>", behind its duration
/// when it has one; `parts` supplies the subject and the duration (see
/// [`RuntimePtClauseParts`]).
fn describe_unhinted_matching_count_pt_for_each_clause(
    target: &str,
    parts: &RuntimePtClauseParts<'_>,
    plural_target: bool,
    power: &Value,
    toughness: &Value,
    until: &Until,
) -> Option<String> {
    let (Value::Count(power_filter), Value::Count(toughness_filter)) = (power, toughness) else {
        return None;
    };
    if power_filter != toughness_filter {
        return None;
    }
    let each_text = describe_create_for_each_count(power)?;
    let gets = if plural_target { "get" } else { "gets" };
    match until {
        Until::Forever => Some(format!(
            "{}{gets} +1/+1 for each {each_text}",
            (parts.subject)()
        )),
        Until::EndOfTurn => {
            // The duration leads; a composer that takes it apart from the
            // clause gets the clause from its subject on.
            let duration = (parts.duration)(" until end of turn".to_string());
            Some(if duration.is_empty() {
                // With its subject the clause is the sentence's opening.
                let subject = (parts.subject)();
                let clause = format!("{subject}{gets} +1/+1 for each {each_text}");
                if subject.is_empty() { clause } else { capitalize_first(&clause) }
            } else {
                format!(
                    "{}, {target} {gets} +1/+1 for each {each_text}",
                    capitalize_first(duration.trim_start())
                )
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod unhinted_count_pt_for_each_tests {
    use super::*;

    #[test]
    fn card_name_title_case_preserves_small_hyphen_words() {
        assert_eq!(
            title_case_card_name_fragment("eight-and-a-half-tails"),
            "Eight-and-a-Half-Tails"
        );
    }

    fn graveyard_permanent_count() -> Value {
        Value::Count(
            ObjectFilter::permanent_card()
                .in_zone(Zone::Graveyard)
                .owned_by(PlayerFilter::You),
        )
    }

    #[test]
    fn renders_matching_unhinted_counts_as_plus_one_for_each() {
        let count = graveyard_permanent_count();

        assert_eq!(
            describe_unhinted_matching_count_pt_for_each(
                "this creature",
                false,
                &count,
                &count,
                &Until::EndOfTurn,
            )
            .as_deref(),
            Some(
                "Until end of turn, this creature gets +1/+1 for each permanent card in your graveyard"
            )
        );
        assert_eq!(
            describe_unhinted_matching_count_pt_for_each(
                "Umbris",
                false,
                &count,
                &count,
                &Until::Forever,
            )
            .as_deref(),
            Some("Umbris gets +1/+1 for each permanent card in your graveyard")
        );
    }

    #[test]
    fn rejects_hinted_scaled_mismatched_and_non_end_of_turn_shapes() {
        let count = graveyard_permanent_count();
        let hinted = count.clone().with_surface_hint(ValueSurfaceHint::WhereXIs);
        let scaled = Value::Scaled(Box::new(count.clone()), 2);
        let hand_count = Value::Count(ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
            zone: Some(Zone::Hand),
            owner: Some(PlayerFilter::You),
            ..Default::default()
        }));

        for (power, toughness, until) in [
            (&hinted, &hinted, Until::EndOfTurn),
            (&scaled, &scaled, Until::EndOfTurn),
            (&count, &hand_count, Until::EndOfTurn),
            (&count, &count, Until::YourNextTurn),
        ] {
            assert!(
                describe_unhinted_matching_count_pt_for_each(
                    "this creature",
                    false,
                    power,
                    toughness,
                    &until,
                )
                .is_none()
            );
        }
    }

    #[test]
    fn negative_dynamic_axes_keep_the_sign_out_of_the_where_x_basis() {
        let count = Value::Count(
            ObjectFilter::artifact()
                .in_zone(Zone::Battlefield)
                .controlled_by(PlayerFilter::You),
        )
        .with_surface_hint(ValueSurfaceHint::WhereXIs);
        let negative_count = Value::Scaled(Box::new(count.clone()), -1);

        assert_eq!(
            describe_dynamic_runtime_pt_with_where_x(
                "target creature",
                false,
                None,
                &negative_count,
                &Value::Fixed(0),
                &Until::EndOfTurn,
            )
            .as_deref(),
            Some(
                "target creature gets -X/-0 until end of turn, where X is the number of artifacts you control"
            )
        );
        assert_eq!(
            describe_dynamic_runtime_pt_with_where_x(
                "target creature",
                false,
                None,
                &Value::Fixed(0),
                &negative_count,
                &Until::EndOfTurn,
            )
            .as_deref(),
            Some(
                "target creature gets -0/-X until end of turn, where X is the number of artifacts you control"
            )
        );
        assert_eq!(
            describe_dynamic_runtime_pt_with_where_x(
                "target creature",
                false,
                None,
                &count,
                &negative_count,
                &Until::EndOfTurn,
            )
            .as_deref(),
            Some(
                "target creature gets +X/-X until end of turn, where X is the number of artifacts you control"
            )
        );
        assert_eq!(
            describe_dynamic_runtime_pt_with_where_x(
                "target creature",
                false,
                None,
                &negative_count,
                &count,
                &Until::EndOfTurn,
            )
            .as_deref(),
            Some(
                "target creature gets -X/+X until end of turn, where X is the number of artifacts you control"
            )
        );
    }
}

pub(crate) fn describe_source_reference_surface_text(
    surface: &crate::target::SourceReferenceSurface,
) -> String {
    match surface {
        crate::target::SourceReferenceSurface::ThisPermanentType(text) => {
            match text.to_ascii_lowercase().as_str() {
                "this aura" => "this Aura".to_string(),
                "this class" => "this Class".to_string(),
                "this equipment" => "this Equipment".to_string(),
                "this fortification" => "this Fortification".to_string(),
                "this saga" => "this Saga".to_string(),
                "this siege" => "this Siege".to_string(),
                "this vehicle" | "vehicle" => "this Vehicle".to_string(),
                _ => surface.display_text().trim_end_matches('.').to_string(),
            }
        }
        _ => surface.display_text(),
    }
}

fn nested_granted_ability_surface(mut text: String) -> String {
    if text.contains('"') {
        text = text.replace('"', "'");
    }
    text
}

fn has_terminal_ability_punctuation(text: &str) -> bool {
    let text = text.trim_end();
    if text.ends_with(['.', '!', '?']) {
        return true;
    }
    text.strip_suffix(['\'', '"'])
        .is_some_and(|inner| inner.ends_with(['.', '!', '?']))
}

pub(crate) fn apply_continuous_source_reference_text(
    effect: &crate::effects::ApplyContinuousEffect,
) -> String {
    effect
        .source_reference_surface
        .as_ref()
        .map(describe_source_reference_surface_text)
        .unwrap_or_else(|| ironsmith_core::filter_model::this_src().to_string())
}

pub(crate) fn describe_basic_land_type_pt_for_each(
    power: &Value,
    toughness: &Value,
) -> Option<String> {
    // An authored "+X/+X ..., where X is the number of basic land types"
    // (Radha, Coalition Warlord) keeps its where-X surface.
    if power.has_surface_hint(ValueSurfaceHint::WhereXIs)
        && toughness.has_surface_hint(ValueSurfaceHint::WhereXIs)
    {
        return None;
    }
    let power_multiplier = basic_land_types_multiplier(power);
    let toughness_multiplier = basic_land_types_multiplier(toughness);

    let (power_per, toughness_per, filter) = match (power_multiplier, toughness_multiplier) {
        (Some((power_filter, power_per)), Some((toughness_filter, toughness_per))) => {
            if power_filter != toughness_filter {
                return None;
            }
            (power_per, toughness_per, power_filter)
        }
        (Some((filter, power_per)), None) if matches!(toughness, Value::Fixed(0)) => {
            (power_per, 0, filter)
        }
        (None, Some((filter, toughness_per))) if matches!(power, Value::Fixed(0)) => {
            (0, toughness_per, filter)
        }
        _ => return None,
    };

    let each_text =
        describe_basic_land_type_among(filter);
    Some(format!(
        "{}/{} for each {each_text}",
        describe_signed_i32(power_per),
        describe_signed_i32(toughness_per)
    ))
}

pub(crate) fn describe_signed_i32(value: i32) -> String {
    if value >= 0 {
        format!("+{value}")
    } else {
        value.to_string()
    }
}

pub(crate) fn choose_spec_is_plural(spec: &ChooseSpec) -> bool {
    effect_text_shared::choose_spec_is_plural(spec)
}

pub(crate) fn choose_spec_allows_multiple(spec: &ChooseSpec) -> bool {
    match spec {
        ChooseSpec::SurfaceHinted { spec, .. } => choose_spec_allows_multiple(spec),
        ChooseSpec::Target(inner) => choose_spec_allows_multiple(inner),
        ChooseSpec::All(_) | ChooseSpec::EachPlayer(_) => true,
        ChooseSpec::WithCount(inner, count) => {
            if count.is_dynamic_x() {
                true
            } else if let Some(max) = count.max {
                max > 1 || choose_spec_allows_multiple(inner)
            } else {
                true
            }
        }
        _ => false,
    }
}

pub(crate) fn choose_spec_dynamic_count_value_where_clause(spec: &ChooseSpec) -> Option<String> {
    match spec {
        ChooseSpec::SurfaceHinted { spec, .. } | ChooseSpec::Target(spec) => {
            choose_spec_dynamic_count_value_where_clause(spec)
        }
        // The count names a prior effect's result inline ("return up to
        // that many target ... cards", Loamcrafter Faun), so no X needs
        // defining.
        ChooseSpec::WithCountValue(_, count, value)
            if count.is_dynamic_x()
                && matches!(
                    value.unhinted(),
                    Value::EffectMetric { metric: crate::effect::EffectMetric::Count, .. }
                ) =>
        {
            None
        }
        ChooseSpec::WithCountValue(_, count, value) if count.is_dynamic_x() => {
            let basis = if value.has_surface_hint(ValueSurfaceHint::PriorEffectResult) {
                "the result".to_string()
            } else {
                describe_where_x_basis(value)
                    .unwrap_or_else(|| describe_value(value))
            };
            Some(format!(", where X is {basis}"))
        }
        _ => None,
    }
}

/// A set rendered with its authored distributive "each" reads as singular
/// ("each creature ... to its owner's hand").
fn choose_spec_renders_distributive_each(spec: &ChooseSpec) -> bool {
    matches!(spec.base(), ChooseSpec::All(_)) && describe_choose_spec(spec).starts_with("each ")
}

pub(crate) fn owner_hand_phrase_for_spec(spec: &ChooseSpec) -> &'static str {
    if choose_spec_is_plural(spec) && !choose_spec_renders_distributive_each(spec) {
        "their owners' hands"
    } else {
        "its owner's hand"
    }
}

pub(crate) fn owner_library_phrase_for_spec(spec: &ChooseSpec) -> &'static str {
    if choose_spec_is_plural(spec) && !choose_spec_renders_distributive_each(spec) {
        "their owners' libraries"
    } else {
        "its owner's library"
    }
}

pub(crate) fn describe_put_counter_phrase(count: &Value, counter_type: CounterType) -> String {
    let counter_name = counter_type.description().into_owned();
    if let Some(multiplier) = counters_removed_this_way_multiplier(count)
        && multiplier > 0
    {
        let counter_phrase = if multiplier == 1 {
            with_indefinite_article(&format!("{counter_name} counter"))
        } else {
            let amount = number_word(multiplier).unwrap_or_else(|| multiplier.to_string());
            format!("{amount} {counter_name} counters")
        };
        return format!("{counter_phrase} for each counter removed this way");
    }
    if let Value::SurfaceHinted { value, hints } = count
        && hints.contains(&ValueSurfaceHint::UpTo)
    {
        let inner = describe_put_counter_phrase(value, counter_type);
        return format!("up to {inner}");
    }
    if let Some(amount) = describe_effect_count_backref(count) {
        return format!("{amount} {counter_name} counters");
    }
    // "put that number of +1/+1 counters on target creature" (Yuna): the
    // triggering object's last-known counter total.
    if count.has_surface_hint(ValueSurfaceHint::TriggeringObjectCountersItHad) {
        return format!("that number of {counter_name} counters");
    }
    // "a +1/+1 counter on it for each other Zombie you control and each
    // Zombie card in your graveyard" (Unbreathing Horde): a sum of counts.
    if let Value::Add(left, right) = count.unhinted()
        && let (Value::Count(left), Value::Count(right)) = (left.unhinted(), right.unhinted())
    {
        return format!(
            "{} for each {} and each {}",
            with_indefinite_article(&format!("{counter_name} counter")),
            describe_for_each_filter(left),
            describe_for_each_filter(right)
        );
    }
    if count.has_surface_hint(ValueSurfaceHint::EqualTo) {
        let amount = count
            .clone()
            .without_surface_hint(ValueSurfaceHint::EqualTo);
        return format!(
            "a number of {counter_name} counters equal to {}",
            describe_value(&amount)
        );
    }
    // "three +1/+1 counters for each {G}{G} spent to cast it" (Clay
    // Champion): repeated equal for-each addends are one multiplier.
    if matches!(count.unhinted(), Value::Add(..))
        && let Some((multiplier, basis)) =
            crate::compiled_text::describe_for_each_multiplier_and_basis(count)
        && multiplier > 0
    {
        let counter_phrase = if multiplier == 1 {
            with_indefinite_article(&format!("{counter_name} counter"))
        } else {
            let amount = number_word(multiplier).unwrap_or_else(|| multiplier.to_string());
            format!("{amount} {counter_name} counters")
        };
        return format!("{counter_phrase} for each {basis}");
    }
    match count.unhinted() {
        Value::Fixed(1) => with_indefinite_article(&format!("{counter_name} counter")),
        Value::Fixed(n) if *n > 1 => {
            let n = *n as usize;
            let amount = number_word(n as i32).unwrap_or_else(|| n.to_string());
            format!("{amount} {counter_name} counters")
        }
        // "Whenever you roll a 1 or 2, put that many +1/+1 counters".
        Value::EventValue(crate::effect::EventValueSpec::DieResult) => {
            format!("that many {counter_name} counters")
        }
        // "enters with a +1/+1 counter on it for each mana spent to cast it"
        // (Verazol): one counter per mana spent.
        Value::ManaSpentToCastThisSpell => format!(
            "{} for each mana spent to cast it",
            with_indefinite_article(&format!("{counter_name} counter"))
        ),
        _ => format!(
            "{} {counter_name} counters",
            describe_effect_count_backref(count).unwrap_or_else(|| describe_value(count))
        ),
    }
}

fn describe_those_continuous_noun(filter: &ObjectFilter) -> String {
    // The antecedent filter may retain controller, "other", or other
    // qualifiers from the default branch. A demonstrative set repeats only
    // its grammatical head ("those creatures"), not the full selector.
    if let Some(card_type) = filter.explicit_card_type_noun() {
        return card_type.plural_name().to_ascii_lowercase();
    }
    if filter.card_types.contains(&CardType::Creature) {
        return "creatures".to_string();
    }
    if filter.card_types.contains(&CardType::Land) {
        return "lands".to_string();
    }
    if let [card_type] = filter.card_types.as_slice() {
        return card_type.plural_name().to_ascii_lowercase();
    }
    if filter.card_types.is_empty()
        && filter.all_card_types.is_empty()
        && let [subtype] = filter.subtypes.as_slice()
    {
        return pluralize_noun_phrase(&subtype.to_string());
    }
    if filter.zone.is_some_and(|zone| zone != Zone::Battlefield) || filter.has_explicit_card_noun()
    {
        "cards".to_string()
    } else {
        "permanents".to_string()
    }
}

#[cfg(test)]
mod those_continuous_noun_tests {
    use super::*;

    #[test]
    fn demonstrative_union_uses_its_preserved_type_noun() {
        let mut union = ObjectFilter::default();
        union.any_of = vec![ObjectFilter::default(), ObjectFilter::default()];
        union.set_explicit_card_type_noun(Some(CardType::Creature));
        assert_eq!(describe_those_continuous_noun(&union), "creatures");

        union.set_explicit_card_type_noun(None);
        assert_eq!(
            describe_those_continuous_noun(&union),
            "permanents",
            "an unsurfaced exact-object union must not guess a creature antecedent"
        );
    }
}

pub(crate) fn describe_apply_continuous_target(
    effect: &crate::effects::ApplyContinuousEffect,
) -> (String, bool) {
    let targets_source = effect
        .target_spec
        .as_ref()
        .map(|spec| matches!(spec.unhinted(), ChooseSpec::Source))
        .unwrap_or_else(|| matches!(effect.target, crate::continuous::EffectTarget::Source));
    if targets_source && let Some(surface) = effect.source_reference_surface.as_ref() {
        return (describe_source_reference_surface_text(surface), false);
    }
    // "For each player, choose up to one other target artifact or creature
    // that player controls. ... the chosen permanents become ..." (Kitesail
    // Larcenist): the per-player target choices are one chosen set.
    if let crate::continuous::EffectTarget::Filter(filter) = &effect.target
        && let [constraint] = filter.tagged_constraints.as_slice()
        && constraint.relation == TaggedOpbjectRelation::IsTaggedObject
        && constraint.tag.as_str() == effect_text_shared::ABILITY_CONTROLLER_TARGET_CHOICE_TAG
        && filter.card_types.len() > 1
    {
        return ("the chosen permanents".to_string(), true);
    }
    // "gain control of that creature" (Charisma): the trigger's
    // damaged object is the single creature the damage event names.
    if let crate::continuous::EffectTarget::Filter(filter) = &effect.target
        && let [constraint] = filter.tagged_constraints.as_slice()
        && constraint.tag.as_str() == "damaged"
        && constraint.relation == TaggedOpbjectRelation::IsTaggedObject
        && {
            let mut rest = filter.clone();
            rest.tagged_constraints.clear();
            rest.zone = None;
            rest.union_surface = Default::default();
            rest.card_types.retain(|card_type| *card_type != CardType::Creature);
            rest == ObjectFilter::default()
        }
        && filter.card_types == [CardType::Creature]
    {
        return ("that creature".to_string(), false);
    }
    let chosen_complement_filter = effect
        .target_spec
        .as_ref()
        .and_then(|spec| match spec.unhinted() {
            ChooseSpec::Object(filter) | ChooseSpec::All(filter) => Some(filter),
            _ => None,
        })
        .or(match &effect.target {
            crate::continuous::EffectTarget::Filter(filter) => Some(filter),
            _ => None,
        });
    if effect.runtime_modifications.iter().any(|modification| {
        matches!(
            modification,
            crate::effects::continuous::RuntimeModification::CopyOf { .. }
                | crate::effects::continuous::RuntimeModification::CopyOfWithAbilities { .. }
        )
    }) && let Some(filter) = chosen_complement_filter
        && let Some(chosen) = filter
            .source_surface
            .as_ref()
            .map(crate::target::SourceReferenceSurface::display_text)
            .filter(|surface| surface.starts_with("the chosen "))
        && filter
            .tagged_constraints
            .iter()
            .any(|constraint| constraint.relation == TaggedOpbjectRelation::IsNotTaggedObject)
    {
        let mut base_filter = filter.clone();
        base_filter
            .tagged_constraints
            .retain(|constraint| constraint.relation != TaggedOpbjectRelation::IsNotTaggedObject);
        base_filter.source_surface = None;
        let base = base_filter.describe().without_article().to_string();
        return (format!("Each {base} other than {chosen}"), false);
    }
    if effect.target_spec.is_none()
        && let crate::continuous::EffectTarget::Filter(filter) = &effect.target
        && let Some(subject) = describe_attached_and_related_creatures_filter(filter)
    {
        return (subject, true);
    }
    // "Creatures you control have base power and toughness X/X" (Biomass
    // Mutation): a base-P/T setting over a bare plural subject keeps the
    // plural; Oracle's "each creature ... has" records an `Each` quantifier.
    if effect.set_quantifier_surface.is_none()
        && matches!(
            effect.modification,
            Some(crate::continuous::Modification::SetPowerToughness {
                sublayer: crate::continuous::PtSublayer::Setting,
                ..
            })
        )
        && effect.additional_modifications.is_empty()
        && effect.runtime_modifications.is_empty()
        && let crate::continuous::EffectTarget::Filter(target_filter) = &effect.target
        && let Some(ChooseSpec::Object(filter)) = effect.target_spec.as_ref().map(ChooseSpec::unhinted)
        && filter == target_filter
        && !filter.other
        && !filter.source
        && filter.zone == Some(Zone::Battlefield)
        && filter.source_surface.is_none()
        && filter.tagged_constraints.is_empty()
    {
        return (pluralize_noun_phrase(&filter.description()), true);
    }
    let (mut target, mut plural) = effect_text_shared::describe_apply_continuous_target(
        effect,
        describe_choose_spec,
        |filter| pluralize_noun_phrase(&filter.description()),
    );
    if let crate::continuous::EffectTarget::Filter(filter) = &effect.target
        && let Some(action) = prior_effect_action_for_filter(filter)
    {
        target = format!(
            "{target} {} this way",
            describe_prior_effect_action_clause(action)
        );
    }
    match effect.set_quantifier_surface {
        Some(ironsmith_core::SetQuantifierSurface::All) => {
            target = format!("all {target}");
            plural = true;
        }
        Some(ironsmith_core::SetQuantifierSurface::Each)
            if effect
                .target_spec
                .as_ref()
                .is_some_and(|spec| matches!(spec.base(), ChooseSpec::Tagged(_))) =>
        {
            target = "each of them".to_string();
            plural = false;
        }
        Some(ironsmith_core::SetQuantifierSurface::Each)
            if effect.target_spec.is_some() && plural =>
        {
            target.push_str(" each");
        }
        Some(ironsmith_core::SetQuantifierSurface::Each) => {
            if let crate::continuous::EffectTarget::Filter(filter) = &effect.target {
                let describe = || {
                    describe_relative_characteristic_list_filter(filter)
                        .unwrap_or_else(|| describe_object_filter_with_fixed_pt_shorthand(filter))
                };
                // "Each" governs the phrase, so the exclusion of the source
                // reads "other", not "another".
                let description = if filter.other {
                    ironsmith_core::filter_model::with_quantified_description(describe)
                } else {
                    describe()
                };
                let description = strip_indefinite_article(&description);
                target = format!("Each {description}");
                plural = false;
            }
        }
        Some(ironsmith_core::SetQuantifierSurface::They) => {
            target = "They".to_string();
            plural = true;
        }
        Some(ironsmith_core::SetQuantifierSurface::Those) => {
            if target.to_ascii_lowercase().starts_with("those ") {
                target = capitalize_first(&target);
                plural = true;
            } else if let Some(filter) = effect
                .target_spec
                .as_ref()
                .and_then(|spec| match spec.base() {
                    ChooseSpec::Object(filter) => Some(filter),
                    _ => None,
                })
                .or(match &effect.target {
                    crate::continuous::EffectTarget::Filter(filter) => Some(filter),
                    _ => None,
                })
            {
                target = format!("Those {}", describe_those_continuous_noun(filter));
                plural = true;
            } else if plural {
                target = format!("Those {target}");
            }
        }
        None => {}
    }
    (target, plural)
}

pub(crate) fn describe_attached_and_related_creatures_filter(
    filter: &ObjectFilter,
) -> Option<String> {
    let [first, second] = filter.any_of.as_slice() else {
        return None;
    };

    for (attached, related) in [(first, second), (second, first)] {
        let [attached_constraint] = attached.tagged_constraints.as_slice() else {
            continue;
        };
        if attached_constraint.relation != TaggedOpbjectRelation::IsTaggedObject
            || !matches!(attached_constraint.tag.as_str(), "enchanted" | "equipped" | "fortified")
        {
            continue;
        }

        let tag = &attached_constraint.tag;
        if related.tagged_constraints.len() != 2
            || !related.tagged_constraints.iter().any(|constraint| {
                constraint.tag.as_str() == tag.as_str()
                    && constraint.relation == TaggedOpbjectRelation::IsNotTaggedObject
            })
            || !related.tagged_constraints.iter().any(|constraint| {
                constraint.tag.as_str() == tag.as_str()
                    && constraint.relation == TaggedOpbjectRelation::SharesSubtypeWithTagged
            })
        {
            continue;
        }

        let mut attached_base = attached.clone();
        attached_base.tagged_constraints.clear();
        let mut related_base = related.clone();
        related_base.tagged_constraints.clear();
        if attached_base != related_base
            || attached_base.card_types.as_slice() != [CardType::Creature]
        {
            continue;
        }

        let mut outer_base = filter.clone();
        outer_base.any_of.clear();
        let outer_zone = outer_base.zone.take();
        if outer_base != ObjectFilter::default()
            || outer_zone.is_some_and(|zone| attached_base.zone != Some(zone))
        {
            continue;
        }

        let attached_subject = attached.description();
        let related_subject =
            pluralize_noun_phrase(related_base.describe().without_article());
        return Some(format!(
            "{attached_subject} and other {related_subject} that share a creature type with it"
        ));
    }

    None
}

pub(crate) fn source_generic_ability_grant_target_surface(
    effect: &crate::effects::ApplyContinuousEffect,
) -> Option<String> {
    if !matches!(effect.target, crate::continuous::EffectTarget::Source) {
        return None;
    }
    let crate::continuous::Modification::AddAbilityGeneric(ability) =
        effect.modification.as_ref()?
    else {
        return None;
    };
    if !matches!(
        ability.kind,
        crate::ability::AbilityKind::Triggered(_) | crate::ability::AbilityKind::Activated(_)
    ) {
        return None;
    }
    effect
        .source_reference_surface
        .as_ref()
        .map(describe_source_reference_surface_text)
}

pub(crate) fn granted_ability_self_subject_for_apply_continuous(
    effect: &crate::effects::ApplyContinuousEffect,
) -> &str {
    let targets_source = effect
        .target_spec
        .as_ref()
        .map(|spec| matches!(spec.unhinted(), ChooseSpec::Source))
        .unwrap_or_else(|| matches!(effect.target, crate::continuous::EffectTarget::Source));
    if targets_source
        && let Some(crate::target::SourceReferenceSurface::ThisPermanentType(text)) =
            effect.source_reference_surface.as_ref()
    {
        return text;
    }
    // "That permanent gains ... "When this permanent leaves the
    // battlefield, ..."" (Terminal Velocity): a granted trigger that names its
    // own object with an authored "this <noun>" surface fixes the self
    // subject for every granted ability when the grant target is a tagged
    // back-reference of unknown type.
    if let Some(spec) = &effect.target_spec
        && matches!(spec.base(), ChooseSpec::Tagged(_))
        && let Some(surface) = effect
            .modification
            .iter()
            .chain(effect.additional_modifications.iter())
            .find_map(|modification| {
                let crate::continuous::Modification::AddAbilityGeneric(ability) = modification
                else {
                    return None;
                };
                let crate::ability::AbilityKind::Triggered(triggered) = &ability.kind else {
                    return None;
                };
                let zone_change = triggered
                    .trigger
                    .downcast_ref::<crate::triggers::ZoneChangeTrigger>()?;
                match zone_change.this_object_surface.as_ref()? {
                    crate::target::SourceReferenceSurface::ThisPermanentType(text)
                        if text.starts_with("this ") =>
                    {
                        Some(text.as_str())
                    }
                    _ => None,
                }
            })
    {
        return surface;
    }
    if let Some(spec) = &effect.target_spec {
        return granted_ability_self_subject_for_choose_spec(spec);
    }
    match &effect.target {
        crate::continuous::EffectTarget::Filter(filter) => {
            granted_ability_self_subject_for_filter(filter)
        }
        crate::continuous::EffectTarget::AllCreatures => "this creature",
        crate::continuous::EffectTarget::AllPermanents
        | crate::continuous::EffectTarget::Specific(_)
        | crate::continuous::EffectTarget::Source
        | crate::continuous::EffectTarget::AttachedTo(_) => "this permanent",
    }
}

fn is_sunburst_counter_grant(
    ability: &crate::static_abilities::StaticAbility,
    counter: CounterType,
    creature_arm: bool,
) -> bool {
    let Some(model) = ability.compiled_model() else {
        return false;
    };
    let ironsmith_core::StaticAbilityPayload::Conditional {
        ability: inner,
        condition,
        ..
    } = &model.payload
    else {
        return false;
    };
    let ironsmith_core::StaticAbilityPayload::EntersWithCountersValue {
        counter: found_counter,
        count,
    } = &inner.payload
    else {
        return false;
    };
    if *found_counter != counter || *count != Value::ColorsOfManaSpentToCastThisSpell {
        return false;
    }

    let creature_filter = ObjectFilter::creature();
    if creature_arm {
        matches!(condition, Condition::SourceMatches(filter) if filter == &creature_filter)
    } else {
        matches!(
            condition,
            Condition::Not(inner)
                if matches!(inner.as_ref(), Condition::SourceMatches(filter) if filter == &creature_filter)
        )
    }
}

fn is_structural_sunburst_grant(effect: &crate::effects::ApplyContinuousEffect) -> bool {
    if effect.until != Until::Forever
        || effect.condition.is_some()
        || !effect.runtime_modifications.is_empty()
    {
        return false;
    }
    let Some(crate::continuous::Modification::AddAbility(marker)) = &effect.modification else {
        return false;
    };
    if marker.id() != crate::static_abilities::StaticAbilityId::KeywordMarker
        || !marker.display().trim().eq_ignore_ascii_case("sunburst")
    {
        return false;
    }
    let [first, second] = effect.additional_modifications.as_slice() else {
        return false;
    };
    let (
        crate::continuous::Modification::AddAbility(first),
        crate::continuous::Modification::AddAbility(second),
    ) = (first, second)
    else {
        return false;
    };

    (is_sunburst_counter_grant(first, CounterType::PlusOnePlusOne, true)
        && is_sunburst_counter_grant(second, CounterType::Charge, false))
        || (is_sunburst_counter_grant(second, CounterType::PlusOnePlusOne, true)
            && is_sunburst_counter_grant(first, CounterType::Charge, false))
}

fn is_vanishing_upkeep_ability(ability: &Ability) -> bool {
    if ability.functional_zones != [Zone::Battlefield] {
        return false;
    }
    let AbilityKind::Triggered(triggered) = &ability.kind else {
        return false;
    };
    if !matches!(
        triggered.intervening_if,
        None | Some(Condition::SourceHasCounterAtLeast {
            counter_type: CounterType::Time,
            count: 1,
            ..
        })
    ) || !triggered.choices.is_empty()
        || triggered
            .trigger
            .downcast_ref::<crate::triggers::BeginningOfUpkeepTrigger>()
            .is_none_or(|trigger| trigger.player != PlayerFilter::You)
    {
        return false;
    }
    let [effect] = triggered.effects.flattened_default_effects() else {
        return false;
    };
    effect
        .downcast_ref::<crate::effects::RemoveCountersEffect>()
        .is_some_and(|remove| {
            remove.counter_type == CounterType::Time
                && remove.count == Value::Fixed(1)
                && matches!(remove.target, ChooseSpec::Source)
        })
}

fn is_vanishing_last_counter_ability(ability: &Ability) -> bool {
    if ability.functional_zones != [Zone::Battlefield] {
        return false;
    }
    let AbilityKind::Triggered(triggered) = &ability.kind else {
        return false;
    };
    if triggered.intervening_if.is_some() || !triggered.choices.is_empty() {
        return false;
    }
    let is_last_time_counter = if let Some(trigger) = triggered
        .trigger
        .downcast_ref::<crate::triggers::CounterRemovedFromTrigger>(
    ) {
        trigger.filter == ObjectFilter::source()
            && trigger.counter_type == Some(CounterType::Time)
            && trigger.last
            && !trigger.one_or_more
            && !trigger.caused_by_source
    } else {
        triggered
            .trigger
            .downcast_ref::<crate::triggers::CustomTrigger>()
            .is_some_and(|trigger| {
                trigger.id == "vanishing-last-time-counter-removed"
            })
    };
    if !is_last_time_counter {
        return false;
    }
    let [effect] = triggered.effects.flattened_default_effects() else {
        return false;
    };
    effect
        .downcast_ref::<crate::effects::SacrificeTargetEffect>()
        .is_some_and(|sacrifice| matches!(sacrifice.target, ChooseSpec::Source))
}

fn is_structural_vanishing_grant(effect: &crate::effects::ApplyContinuousEffect) -> bool {
    if effect.until != Until::Forever
        || effect.condition.is_some()
        || !effect.runtime_modifications.is_empty()
    {
        return false;
    }
    let Some(crate::continuous::Modification::AddAbilityGeneric(upkeep)) = &effect.modification
    else {
        return false;
    };
    let [crate::continuous::Modification::AddAbilityGeneric(last_counter)] =
        effect.additional_modifications.as_slice()
    else {
        return false;
    };
    is_vanishing_upkeep_ability(upkeep) && is_vanishing_last_counter_ability(last_counter)
}

/// Recognize a self-copy whose target is one of the creature cards linked to
/// the source's own exile collection. Besides giving the target its authored
/// noun, this exact typed shape retains the comma before a following copy
/// exception without changing older copy templates that intentionally omit it.
fn source_linked_exiled_creature_copy_surface(
    effect: &crate::effects::ApplyContinuousEffect,
    source: &ChooseSpec,
) -> Option<String> {
    if !matches!(effect.target, crate::continuous::EffectTarget::Source) {
        return None;
    }
    let (source, targeted) = match source.unhinted() {
        ChooseSpec::Target(inner) => (inner.as_ref(), true),
        source => (source, false),
    };
    let source = match source.unhinted() {
        ChooseSpec::WithCount(inner, count) if count.is_single() => inner.as_ref(),
        source => source,
    };
    let ChooseSpec::Object(filter) = source.unhinted() else {
        return None;
    };
    if filter.zone != Some(Zone::Exile)
        || filter.card_types.as_slice() != [CardType::Creature]
        || !filter.tagged_constraints.iter().any(|constraint| {
            constraint.relation == TaggedOpbjectRelation::IsTaggedObject
                && constraint.tag.as_str() == crate::tag::SOURCE_EXILED_TAG
        })
    {
        return None;
    }
    let mut residual = filter.clone();
    residual.zone = None;
    residual.card_types.clear();
    residual.tagged_constraints.retain(|constraint| {
        !(constraint.relation == TaggedOpbjectRelation::IsTaggedObject
            && constraint.tag.as_str() == crate::tag::SOURCE_EXILED_TAG)
    });
    residual.set_explicit_card_noun(false);
    residual.set_explicit_card_type_noun(None);
    (residual == ObjectFilter::default()).then(|| {
        if targeted {
            "target creature card exiled with it".to_string()
        } else {
            "a creature card exiled with it".to_string()
        }
    })
}

/// "become a copy of an artifact or creature card from among those cards"
/// (Spirit of Resilience): a single choice among the triggering event's cards
/// that also satisfy a characteristic filter.
fn triggering_group_choice_copy_surface(source: &ChooseSpec) -> Option<String> {
    let ChooseSpec::WithCount(inner, count) = source.unhinted() else {
        return None;
    };
    if !is_exactly_one_choice(count) {
        return None;
    }
    let ChooseSpec::Object(filter) = inner.unhinted() else {
        return None;
    };
    let [constraint] = filter.tagged_constraints.as_slice() else {
        return None;
    };
    if constraint.relation != TaggedOpbjectRelation::IsTaggedObject
        || constraint.tag.as_str() != "triggering"
        || filter.card_types.is_empty()
        || filter.zone.is_some()
        || !filter.union_surface.explicit_card_noun()
    {
        return None;
    }
    let mut residual = filter.clone();
    residual.tagged_constraints.clear();
    let description = residual.description();
    let description = description.trim();
    if description.is_empty() {
        return None;
    }
    Some(format!(
        "{} from among those cards",
        with_indefinite_article(strip_indefinite_article(description))
    ))
}

pub(crate) fn describe_apply_continuous_clauses(
    effect: &crate::effects::ApplyContinuousEffect,
    plural_target: bool,
) -> Vec<String> {
    let self_subject = granted_ability_self_subject_for_apply_continuous(effect);
    describe_apply_continuous_clauses_with_self_subject(effect, plural_target, self_subject)
}

pub(crate) fn describe_apply_continuous_clauses_with_self_subject(
    effect: &crate::effects::ApplyContinuousEffect,
    plural_target: bool,
    self_subject: &str,
) -> Vec<String> {
    // Abilities a continuous effect grants name their recipient, never the
    // card applying the effect, unless the recipient is the card itself:
    // "this Vehicle gains "Whenever this Vehicle deals combat damage ..."".
    let targets_source = effect
        .target_spec
        .as_ref()
        .map(|spec| matches!(spec.unhinted(), ChooseSpec::Source))
        .unwrap_or_else(|| matches!(effect.target, crate::continuous::EffectTarget::Source));
    let _recipient_self = match crate::compiled_text::card_self_subject() {
        Some(subject) if targets_source => {
            ironsmith_core::filter_model::SourceSelfReferenceScope::install(subject)
        }
        _ => ironsmith_core::filter_model::SourceSelfReferenceScope::suspend_card_name(),
    };
    let gets = if plural_target { "get" } else { "gets" };
    let has = if plural_target { "have" } else { "has" };
    let gains = if plural_target { "gain" } else { "gains" };
    let loses = if plural_target { "lose" } else { "loses" };
    let add_ability_verb = if (effect.condition == Some(Condition::SourceIsTapped)
        && matches!(effect.until, Until::SourceUntaps))
        || matches!(effect.until, Until::ForAsLongAs(_))
    {
        has
    } else {
        gains
    };
    let has_copy_runtime = effect.runtime_modifications.iter().any(|runtime| {
        matches!(
            runtime,
            crate::effects::continuous::RuntimeModification::CopyOf { .. }
                | crate::effects::continuous::RuntimeModification::CopyOfWithAbilities { .. }
        )
    });

    if is_structural_sunburst_grant(effect) {
        return vec![format!("{gains} sunburst")];
    }
    if is_structural_vanishing_grant(effect) {
        return vec![format!("{gains} vanishing")];
    }
    // "It gains this card's other abilities." (Symbiote Spider-Man): the
    // granted abilities are the source card's other printed abilities.
    if effect.clause_surface
        == Some(ironsmith_core::ContinuousClauseSurface::SourceCardOtherAbilities)
        && effect.runtime_modifications.is_empty()
        && effect
            .modification
            .iter()
            .chain(effect.additional_modifications.iter())
            .all(|modification| {
                matches!(modification, crate::continuous::Modification::AddAbilityGeneric(_))
            })
    {
        return vec![format!("{add_ability_verb} this card's other abilities")];
    }

    let mut clauses = ClauseList::default();

    // "becomes a black Zombie in addition to its other colors and types":
    // one added color set and added subtypes, read as one descriptor.
    if effect.runtime_modifications.is_empty() {
        let modifications = effect
            .modification
            .iter()
            .chain(effect.additional_modifications.iter())
            .filter(|modification| {
                !matches!(
                    modification,
                    crate::continuous::Modification::AddCardTypes(types) if types.is_empty()
                )
            })
            .collect::<Vec<_>>();
        let pair = match modifications.as_slice() {
            [
                crate::continuous::Modification::AddColors(colors),
                crate::continuous::Modification::AddSubtypes(subtypes),
            ]
            | [
                crate::continuous::Modification::AddSubtypes(subtypes),
                crate::continuous::Modification::AddColors(colors),
            ] => Some((*colors, subtypes)),
            _ => None,
        };
        if let Some((colors, subtypes)) = pair
            && !colors.is_empty()
            && !subtypes.is_empty()
        {
            let subtype_words = subtypes
                .iter()
                .map(|subtype| subtype.to_string())
                .collect::<Vec<_>>()
                .join(" ");
            let descriptor = format!(
                "{} {subtype_words}",
                describe_token_color_words(colors, false)
            );
            return vec![if plural_target {
                format!(
                    "become {} in addition to their other colors and types",
                    pluralize_noun_phrase(&descriptor)
                )
            } else {
                format!(
                    "becomes {} in addition to its other colors and types",
                    with_indefinite_article(&descriptor)
                )
            }];
        }
    }

    if let Some(enchant_target) = describe_becomes_aura_enchantment_clause(effect) {
        let verb = if plural_target { "become" } else { "becomes" };
        return vec![format!("{verb} an Aura with enchant {enchant_target}")];
    }
    if let Some(enchant_target) = describe_becomes_aura_with_granted_enchant_clause(effect) {
        let verb = if plural_target { "become" } else { "becomes" };
        return vec![format!("{verb} an Aura with \"enchant {enchant_target}.\"")];
    }

    use crate::continuous::Modification;
    let push_modification = |clauses: &mut ClauseList, m: &Modification| match m {
        crate::continuous::Modification::ModifyPowerToughness { power, toughness } => {
            let power_text = if *power == 0 && *toughness < 0 {
                "-0".to_string()
            } else {
                describe_signed_i32(*power)
            };
            let toughness_text = if *power < 0 && *toughness == 0 {
                "-0".to_string()
            } else {
                describe_signed_i32(*toughness)
            };
            clauses.push(format!("{gets} {}/{}", power_text, toughness_text));
        }
        crate::continuous::Modification::ModifyPower(value) => {
            clauses.push(format!("{gets} {} power", describe_signed_i32(*value)));
        }
        crate::continuous::Modification::ModifyToughness(value) => {
            clauses.push(format!("{gets} {} toughness", describe_signed_i32(*value)));
        }
        crate::continuous::Modification::SwitchPowerToughness => {
            clauses.push("switches power and toughness".to_string());
        }
        crate::continuous::Modification::SetColors(colors) => {
            let colors = if colors.count() == 5 {
                "all colors".to_string()
            } else {
                describe_token_color_words(*colors, true)
            };
            clauses.push(format!("becomes {colors}"));
        }
        crate::continuous::Modification::AddColors(colors) => {
            let verb = if plural_target { "become" } else { "becomes" };
            let other_colors = if plural_target {
                "their other colors"
            } else {
                "its other colors"
            };
            clauses.push(format!(
                "{verb} {} in addition to {other_colors}",
                describe_token_color_words(*colors, false)
            ));
        }
        crate::continuous::Modification::AddCardTypes(card_types) => {
            let mut words: Vec<String> = card_types
                .iter()
                .map(|card_type| describe_card_type_word_local(*card_type).to_string())
                .collect();
            if words.is_empty() {
                return;
            }

            let descriptor = if plural_target {
                if let Some(last) = words.last_mut() {
                    *last = pluralize_word(last);
                }
                words.join(" ")
            } else {
                with_indefinite_article(&words.join(" "))
            };
            let other_types = if plural_target {
                "their other types"
            } else {
                "its other types"
            };
            let verb = if plural_target { "become" } else { "becomes" };
            clauses.push(format!("{verb} {descriptor} in addition to {other_types}"));
        }
        crate::continuous::Modification::SetCardTypes(card_types) => {
            let mut words: Vec<String> = card_types
                .iter()
                .map(|card_type| describe_card_type_word_local(*card_type).to_string())
                .collect();
            if words.is_empty() {
                return;
            }
            let descriptor = if plural_target {
                if let Some(last) = words.last_mut() {
                    *last = pluralize_word(last);
                }
                words.join(" ")
            } else {
                with_indefinite_article(&words.join(" "))
            };
            let verb = if plural_target { "become" } else { "becomes" };
            clauses.push(format!("{verb} {descriptor}"));
        }
        crate::continuous::Modification::AddSubtypes(subtypes) => {
            let mut words: Vec<String> = subtypes.iter().map(ToString::to_string).collect();
            if words.is_empty() {
                return;
            }
            // All five basic land types read "gain(s) all basic land types".
            if subtypes.len() == 5
                && [
                    crate::types::Subtype::Plains,
                    crate::types::Subtype::Island,
                    crate::types::Subtype::Swamp,
                    crate::types::Subtype::Mountain,
                    crate::types::Subtype::Forest,
                ]
                .iter()
                .all(|basic| subtypes.contains(basic))
            {
                clauses.push(format!("{gains} all basic land types"));
                return;
            }

            let descriptor = if plural_target {
                if let Some(last) = words.last_mut() {
                    *last = pluralize_word(last);
                }
                words.join(" ")
            } else {
                with_indefinite_article(&words.join(" "))
            };
            let other_types = if plural_target {
                "their other types"
            } else {
                "its other types"
            };
            let verb = if plural_target { "become" } else { "becomes" };
            clauses.push(format!("{verb} {descriptor} in addition to {other_types}"));
        }
        crate::continuous::Modification::RemoveSubtypes(subtypes) => {
            let words = subtypes
                .iter()
                .map(std::string::ToString::to_string)
                .collect::<Vec<_>>();
            if words.is_empty() {
                return;
            }
            let descriptor = join_with_or(&words);
            if plural_target {
                clauses.push(format!("aren't {}", pluralize_noun_phrase(&descriptor)));
            } else {
                clauses.push(format!("isn't {}", with_indefinite_article(&descriptor)));
            }
        }
        crate::continuous::Modification::AddAllSubtypesOfFamily(family) => {
            if *family == crate::types::SubtypeFamily::Creature {
                clauses.push(format!("{gains} all creature types"));
            }
        }
        crate::continuous::Modification::RemoveAllSubtypesOfFamily(family) => {
            clauses.push(format!("{loses} all {}s", family.type_phrase()));
        }
        // "becomes a 6/6 legendary Horror creature named Fenric" (The Curse
        // of Fenric): the name change is part of the same effect.
        crate::continuous::Modification::SetName(name) => {
            clauses.push(format!(
                "{} named {name}",
                if plural_target { "are" } else { "is" }
            ));
        }
        crate::continuous::Modification::AddSupertypes(supertypes) => {
            let names = supertypes
                .iter()
                .map(|kind| kind.name().to_lowercase())
                .collect::<Vec<_>>();
            if !names.is_empty() {
                clauses.push(format!(
                    "{} {}",
                    if plural_target { "become" } else { "becomes" },
                    join_with_and(&names)
                ));
            }
        }
        crate::continuous::Modification::RemoveSupertypes(supertypes) => {
            let names = supertypes
                .iter()
                .map(|kind| kind.name().to_lowercase())
                .collect::<Vec<_>>();
            if !names.is_empty() {
                // "Target snow land is no longer snow." (Arcum's
                // Weathervane): an indefinite change to an existing object.
                let negation = if matches!(effect.until, Until::Forever)
                    && !has_copy_runtime
                    && effect.target_spec.as_ref().is_some_and(|spec| spec.is_target())
                {
                    if plural_target { "are no longer" } else { "is no longer" }
                } else if plural_target {
                    "aren't"
                } else {
                    "isn't"
                };
                clauses.push(format!("{negation} {}", join_with_or(&names)));
            }
        }
        crate::continuous::Modification::RemoveCardTypes(card_types) => {
            let words = card_types
                .iter()
                .map(|card_type| describe_card_type_word_local(*card_type).to_string())
                .collect::<Vec<_>>();
            if words.is_empty() {
                return;
            }
            let descriptor = join_with_or(&words);
            if plural_target {
                clauses.push(format!("aren't {}", pluralize_noun_phrase(&descriptor)));
            } else {
                clauses.push(format!("isn't {}", with_indefinite_article(&descriptor)));
            }
        }
        crate::continuous::Modification::MakeColorless => {
            clauses.push("becomes colorless".to_string());
        }
        crate::continuous::Modification::SetPowerToughness {
            power,
            toughness,
            sublayer,
        } => {
            let verb = if *sublayer == crate::continuous::PtSublayer::Setting {
                has
            } else {
                gets
            };
            if power.unhinted() == toughness.unhinted()
                && power.has_surface_hint(ValueSurfaceHint::WhereXIs)
            {
                clauses.push(format!("{verb} base power and toughness X/X"));
                return;
            }
            // "Its base power becomes the first result and its base
            // toughness becomes the second result" (Vedalken
            // Squirrel-Whacker): the two ordered die results of one roll.
            if let (
                Value::EffectValue(power_id),
                Value::EffectMetric {
                    effect_id: toughness_id,
                    metric: crate::effect::EffectMetric::OtherNumber,
                    ..
                },
            ) = (power.unhinted(), toughness.unhinted())
                && power_id == toughness_id
            {
                clauses.push(
                    "base power becomes the first result and its base toughness becomes the second result"
                        .to_string(),
                );
                return;
            }
            // "base power and toughness equal to that creature's power and
            // toughness" (Shape Stealer): another object's P/T pair is a
            // value, not a literal N/N.
            let pair = match base_power_toughness_pair_reading(power, toughness) {
                BasePowerToughnessPair::SharedOwner(pair) => format!("equal to {pair}"),
                BasePowerToughnessPair::Literal(pair) => pair,
            };
            clauses.push(format!("{verb} base power and toughness {pair}"));
        }
        crate::continuous::Modification::SetPower { value, sublayer } => {
            let verb = if *sublayer == crate::continuous::PtSublayer::Setting {
                has
            } else {
                gets
            };
            clauses.push(format!("{verb} base power {}", describe_value(value)));
        }
        crate::continuous::Modification::SetToughness { value, sublayer } => {
            let verb = if *sublayer == crate::continuous::PtSublayer::Setting {
                has
            } else {
                gets
            };
            clauses.push(format!("{verb} base toughness {}", describe_value(value)));
        }
        crate::continuous::Modification::AddAbility(ability) => {
            if matches!(
                ability.compiled_model().map(|model| &model.payload),
                Some(ironsmith_core::StaticAbilityPayload::CharacteristicDefiningPt { .. })
            ) {
                // The quote opens with its subject, "This creature"; later
                // references to the same object are "it" ("... equal to the
                // number of lore counters on it", Myth Realized).
                let _back_reference = ironsmith_core::filter_model::SourceSelfReferenceScope::install("it");
                let text = describe_static_ability_with_subject(ability, "this creature");
                clauses.push_grant(
                    add_ability_verb,
                    GrantedAbilityItem::quoted(&ironsmith_core::sentence_punctuation::close_sentence(
                        &text,
                    )),
                );
            } else if let Some(inline) = ability.granted_inline_ability() {
                clauses.push(format!(
                    "{add_ability_verb} {}",
                    describe_inline_ability_with_self_subject(inline, self_subject)
                ));
            } else if ability.id() == crate::static_abilities::StaticAbilityId::RuleRestriction {
                // An explicit AddAbility restriction is a complete nested rules
                // sentence. Ordinary inline restrictions use CantEffect instead;
                // collapsing this branch would erase the fact that the object is
                // gaining a quoted ability.
                let mut ability_text = capitalize_first(ability.display().trim());
                if !ability_text.ends_with('.')
                    && !ability_text.ends_with('!')
                    && !ability_text.ends_with('?')
                {
                    ability_text.push('.');
                }
                clauses.push_grant(add_ability_verb, GrantedAbilityItem::quoted(&ability_text));
            } else if !ability.is_keyword() {
                // The granted ability's self-references name its recipient
                // ("This creature can't attack or block unless its
                // controller pays ...", Whipgrass Entangler).
                let _recipient = [
                    "this creature",
                    "this permanent",
                    "this artifact",
                    "this enchantment",
                    "this land",
                    "this planeswalker",
                ]
                .into_iter()
                .find(|subject| *subject == self_subject)
                .map(ironsmith_core::filter_model::SourceSelfReferenceScope::install);
                let text = crate::compiled_text::audit_readings::with_granted_recipient(|| {
                    describe_static_ability_with_subject(ability, self_subject)
                });
                // A granted grant of an activated or triggered ability already
                // ends with that ability's quoted rule and its period (Roar of
                // the Fifth People); any other static rule closes here.
                let sentence = if super::static_reading_ends_with_granted_quote(ability) {
                    capitalize_first(&text)
                } else {
                    ironsmith_core::sentence_punctuation::close_sentence(&capitalize_first(&text))
                };
                clauses.push_grant(add_ability_verb, GrantedAbilityItem::quoted(&sentence));
            } else {
                clauses.push(format!(
                    "{add_ability_verb} {}",
                    lowercase_first(&ability.display())
                ));
            }
        }
        crate::continuous::Modification::RemoveAbility(ability) => {
            if let Some(inline) = ability.granted_inline_ability() {
                clauses.push(format!("{loses} {}", describe_inline_ability(inline)));
            } else {
                clauses.push(format!("{loses} {}", lowercase_first(&ability.display())));
            }
        }
        crate::continuous::Modification::RemoveStaticAbilityFamily(id) => {
            // "lose protection" / "lose ward": every instance of a
            // parameterized keyword family reads as the bare keyword.
            match id {
                crate::static_abilities::StaticAbilityId::Protection => {
                    clauses.push(format!("{loses} protection"));
                }
                crate::static_abilities::StaticAbilityId::Ward => {
                    clauses.push(format!("{loses} ward"));
                }
                _ => {
                    let family = ironsmith_core::filter_model::describe_filter_static_ability(*id)
                        .unwrap_or("such");
                    clauses.push(format!("{loses} all {family} abilities"));
                }
            }
        }
        crate::continuous::Modification::RemoveAbilityGeneric { ability, mode } => {
            let prohibition_suffix = |ability_text: &str| match mode {
                ironsmith_core::AbilityLossMode::Lose => String::new(),
                ironsmith_core::AbilityLossMode::LoseAndCantGain => {
                    format!(" and can't gain {ability_text}")
                }
                ironsmith_core::AbilityLossMode::LoseAndCantHaveOrGain => {
                    format!(" and can't have or gain {ability_text}")
                }
            };
            if matches!(
                ability.kind,
                crate::ability::AbilityKind::Triggered(_)
                    | crate::ability::AbilityKind::Activated(_)
            ) {
                let self_subject = if self_subject == "this spell" {
                    "this creature"
                } else {
                    self_subject
                };
                let ability_text = capitalize_first(
                    &describe_inline_ability_with_self_subject(ability, self_subject),
                );
                let ability_text = format!("\"{ability_text}\"");
                clauses.push(format!(
                    "{loses} {ability_text}{}",
                    prohibition_suffix(&ability_text)
                ));
            } else if let crate::ability::AbilityKind::Static(static_ability) = &ability.kind
                && static_ability.id() == crate::static_abilities::StaticAbilityId::Enchant
            {
                // Enchant is a keyword quoted as written: loses "enchant
                // creature card in a graveyard" (Animate Dead).
                let ability_text = lowercase_first(
                    describe_inline_ability_with_self_subject(ability, self_subject)
                        .trim()
                        .trim_end_matches('.'),
                );
                let ability_text = format!("\"{ability_text}\"");
                clauses.push(format!(
                    "{loses} {ability_text}{}",
                    prohibition_suffix(&ability_text)
                ));
            } else if let crate::ability::AbilityKind::Static(static_ability) = &ability.kind
                && !static_ability.is_keyword()
            {
                // A complete nonkeyword rule is named by quoting its text
                // ("loses "Prevent all damage that would be dealt to this
                // creature."").
                let ability_text = capitalize_first(
                    describe_inline_ability_with_self_subject(ability, self_subject)
                        .trim()
                        .trim_end_matches('.'),
                );
                let ability_text = format!("\"{ability_text}.\"");
                clauses.push(format!(
                    "{loses} {ability_text}{}",
                    prohibition_suffix(&ability_text)
                ));
            } else if let crate::ability::AbilityKind::Static(static_ability) = &ability.kind
                && static_ability.id() == crate::static_abilities::StaticAbilityId::Landwalk
            {
                // A lost landwalk is named by its keyword; the reminder text
                // belongs to a printed keyword line, not to its removal.
                let ability_text =
                    lowercase_first(static_ability.display().trim().trim_end_matches('.'));
                clauses.push(format!("{loses} {ability_text}"));
            } else {
                let ability_text = lowercase_first(&describe_inline_ability_with_self_subject(
                    ability,
                    self_subject,
                ));
                clauses.push(format!(
                    "{loses} {ability_text}{}",
                    prohibition_suffix(&ability_text)
                ));
            }
        }
        crate::continuous::Modification::RemoveAllAbilities => {
            clauses.push(format!("{loses} all abilities"));
        }
        crate::continuous::Modification::AddAbilityGeneric(ability) => {
            if let Some(keyword) = describe_keyword_ability(ability) {
                clauses.push(format!(
                    "{add_ability_verb} {}",
                    lowercase_first(keyword.trim_end_matches('.'))
                ));
            } else if matches!(
                ability.kind,
                crate::ability::AbilityKind::Triggered(_)
                    | crate::ability::AbilityKind::Activated(_)
            ) {
                let self_subject = if self_subject == "this spell" {
                    "this creature"
                } else {
                    self_subject
                };
                let mut ability_text = capitalize_first(
                    &describe_inline_ability_with_self_subject(ability, self_subject),
                );
                ability_text = nested_granted_ability_surface(ability_text);
                if !has_terminal_ability_punctuation(&ability_text) {
                    ability_text.push('.');
                }
                let grant_verb = add_ability_verb;
                clauses.push_grant(grant_verb, GrantedAbilityItem::quoted(&ability_text));
            } else {
                clauses.push(format!(
                    "{gains} {}",
                    describe_inline_ability_with_self_subject(ability, self_subject)
                ));
            }
        }
        crate::continuous::Modification::Restriction(restriction)
            if restriction.kind() == crate::continuous::RestrictionKind::DoesntUntap =>
        {
            clauses.push("can't untap".to_string());
        }
        _ => {}
    };

    // Type-SETTING surface: RemoveAllSubtypesOfFamily(Creature) paired with
    // AddSubtypes renders as the oracle's plain "becomes a Bird Giant"
    // (CR 205.1b replacement), not "loses all creature types and becomes a
    // Bird Giant in addition to its other types". A color set, a base
    // power/toughness set, and an implicit creature type set in the same
    // effect fold into that one clause ("becomes a blue Serpent with base
    // power and toughness 5/5"); the folded clause takes the position of the
    // first folded modification and every other modification keeps its own.
    // A granted "rampage N" keyword carries its CR 702.23 trigger as a
    // generic ability grant; the keyword already names it.
    let grants_rampage_keyword = matches!(
        &effect.modification,
        Some(crate::continuous::Modification::AddAbility(ability))
            if ability.display().trim().to_ascii_lowercase().starts_with("rampage ")
    );
    // "lose all creature types" also strips changeling (CR 702.73a) so the
    // type loss sticks; the type-loss wording already says so.
    let loses_all_creature_types = effect
        .modification
        .iter()
        .chain(effect.additional_modifications.iter())
        .any(|modification| {
            matches!(
                modification,
                crate::continuous::Modification::RemoveAllSubtypesOfFamily(
                    crate::types::SubtypeFamily::Creature
                )
            )
        });
    let is_implied_changeling_loss = |modification: &crate::continuous::Modification| {
        loses_all_creature_types
            && matches!(
                modification,
                crate::continuous::Modification::RemoveAbilityGeneric { ability, mode }
                    if *mode == ironsmith_core::AbilityLossMode::Lose
                        && matches!(&ability.kind, AbilityKind::Static(static_ability)
                            if static_ability.id()
                                == crate::static_abilities::StaticAbilityId::Changeling)
            )
    };
    let modifications = effect
        .modification
        .iter()
        .filter(|modification| !is_implied_changeling_loss(*modification))
        .chain(
            effect
                .additional_modifications
                .iter()
                .filter(|modification| !is_implied_changeling_loss(*modification))
                .filter(|modification| {
                    !(grants_rampage_keyword
                        && matches!(
                            modification,
                            crate::continuous::Modification::AddAbilityGeneric(ability)
                                if matches!(&ability.kind, AbilityKind::Triggered(triggered)
                                    if triggered
                                        .trigger
                                        .downcast_ref::<crate::triggers::ThisBecomesBlockedTrigger>()
                                        .is_some())
                        ))
                })
                .filter(|modification| {
                    !(has_copy_runtime
                        && matches!(
                            modification,
                            crate::continuous::Modification::RemoveSupertypes(_)
                                | crate::continuous::Modification::AddColors(_)
                                | crate::continuous::Modification::AddCardTypes(_)
                                | crate::continuous::Modification::SetCardTypes(_)
                                | crate::continuous::Modification::AddSubtypes(_)
                                | crate::continuous::Modification::SetSubtypes(_)
                                | crate::continuous::Modification::RemoveAllSubtypesOfFamily(_)
                                | crate::continuous::Modification::SetPowerToughness { .. }
                                | crate::continuous::Modification::AddAbility(_)
                                | crate::continuous::Modification::AddAbilityGeneric(_)
                        ))
                }),
        )
        .collect::<Vec<_>>();
    let set_creature_subtypes = creature_subtype_setting_fold(effect, &modifications);
    if let Some(fold) = set_creature_subtypes.as_ref() {
        let anchor = fold.absorbed.iter().copied().min().unwrap_or(0);
        for (index, modification) in modifications.iter().enumerate() {
            if index == anchor {
                clauses.push(fold.describe(plural_target));
            }
            if fold.absorbed.contains(&index) {
                continue;
            }
            push_modification(&mut clauses, modification);
        }
    } else {
        for modification in modifications {
            push_modification(&mut clauses, modification);
        }
    }
    for runtime in &effect.runtime_modifications {
        match runtime {
            crate::effects::continuous::RuntimeModification::CopyOf { source, .. }
            | crate::effects::continuous::RuntimeModification::CopyOfWithAbilities {
                source, ..
            } => {
                let verb = if plural_target { "become" } else { "becomes" };
                let copy_source = source_linked_exiled_creature_copy_surface(effect, source)
                    .or_else(|| triggering_group_choice_copy_surface(source))
                    .unwrap_or_else(|| describe_choose_spec(source));
                clauses.push(format!("{verb} a copy of {copy_source}"));
            }
            crate::effects::continuous::RuntimeModification::ModifyPowerToughness {
                power,
                toughness,
            } => {
                if let Some(for_each_text) = describe_basic_land_type_pt_for_each(power, toughness)
                {
                    clauses.push(format!("{gets} {for_each_text}"));
                } else if power.unhinted() == toughness.unhinted()
                    && power.has_surface_hint(ValueSurfaceHint::WhereXIs)
                {
                    clauses.push(format!("{gets} +X/+X"));
                } else if matches!(power.unhinted(), Value::Fixed(_))
                    && negated_where_x_inner(toughness).is_some()
                {
                    // "+4/-X until end of turn, where X is its toughness
                    // minus 1" (Blood Lust).
                    clauses.push(format!("{gets} {}/-X", describe_signed_value(power)));
                } else {
                    clauses.push(format!(
                        "{gets} {}/{}",
                        describe_power_delta_with_toughness_context(power, toughness),
                        describe_toughness_delta_with_power_context(power, toughness)
                    ));
                }
            }
            crate::effects::continuous::RuntimeModification::ModifyPower { value } => {
                clauses.push(format!("{gets} {} power", describe_signed_value(value)));
            }
            crate::effects::continuous::RuntimeModification::ModifyToughness { value } => {
                clauses.push(format!("{gets} {} toughness", describe_signed_value(value)));
            }
            crate::effects::continuous::RuntimeModification::ChangeControllerToEffectController => {
                clauses.push("changes controller to this effect's controller".to_string());
            }
            crate::effects::continuous::RuntimeModification::ChangeControllerToPlayer(player) => {
                clauses.push(format!(
                    "changes controller to {}",
                    describe_player_filter(player)
                ));
            }
            crate::effects::continuous::RuntimeModification::RemoveAllAbilities => {
                clauses.push(if plural_target {
                    "lose all abilities".to_string()
                } else {
                    "loses all abilities".to_string()
                });
            }
            crate::effects::continuous::RuntimeModification::RemoveThisAbility => {
                clauses.push("loses this ability".to_string());
            }
            crate::effects::continuous::RuntimeModification::CopyAbilityAbsent(marker) => { clauses.push(format!("if it doesn’t have {marker}")); }
            crate::effects::continuous::RuntimeModification::RetainSourceName => { clauses.push("it retains its name".to_string()); }
            crate::effects::continuous::RuntimeModification::ClearCopyManaCost => { clauses.push("has no mana cost".to_string()); }
            crate::effects::continuous::RuntimeModification::RetainSourceColors => {
                clauses.push("keeps its color".to_string());
            }
            crate::effects::continuous::RuntimeModification::SetAuraAttachmentFilter(_) => {
                clauses.push("has enchant restriction".to_string());
            }
        }
    }

    // A single animation adds both the card type and its subtype. Keep them
    // in one copular clause so the compiled surface is itself parseable.
    if matches!(&effect.modification, Some(crate::continuous::Modification::AddCardTypes(types)) if types.as_slice() == [CardType::Creature])
        && let Some(crate::continuous::Modification::AddSubtypes(subtypes)) =
            effect.additional_modifications.first()
        && clauses.len() >= 2
    {
        let descriptor = format!(
            "{} creature",
            subtypes
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(" ")
        );
        let combined = if plural_target {
            format!("become {} in addition to their other types", descriptor)
        } else {
            format!(
                "becomes {} in addition to its other types",
                with_indefinite_article(&descriptor)
            )
        };
        clauses.replace_leading(2, combined);
    }

    // "That creature is a black Zombie in addition to its other colors and
    // types": a permanent color and subtype addition reads as one copular
    // descriptor.
    if effect.modification.as_ref().is_none_or(|modification| {
        matches!(modification, crate::continuous::Modification::AddCardTypes(types) if types.is_empty())
    }) && matches!(effect.until, Until::Forever)
        && effect.runtime_modifications.is_empty()
        && let [
            crate::continuous::Modification::AddColors(colors),
            crate::continuous::Modification::AddSubtypes(subtypes),
        ] = effect.additional_modifications.as_slice()
        && !colors.is_empty()
        && !subtypes.is_empty()
    {
        let descriptor = format!(
            "{} {}",
            describe_token_color_words(*colors, false),
            subtypes
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(" ")
        );
        return vec![if plural_target {
            format!("are {descriptor} in addition to their other colors and types")
        } else {
            format!(
                "is {} in addition to its other colors and types",
                with_indefinite_article(&descriptor)
            )
        }];
    }

    if clauses.len() > 1 {
        // "lose hexproof, indestructible, protection, shroud, and ward"
        // (Shay Cormac): bare keyword losses share one verb.
        let shared_lose_prefix = if plural_target { "lose " } else { "loses " };
        if clauses.iter().all(|clause| {
            clause
                .strip_prefix(shared_lose_prefix)
                .is_some_and(|rest| !rest.contains('"'))
        }) {
            let lost = clauses
                .iter()
                .map(|clause| clause[shared_lose_prefix.len()..].to_string())
                .collect::<Vec<_>>();
            return vec![format!(
                "{shared_lose_prefix}{}",
                join_granted_ability_list(&lost)
            )];
        }
        let shared_gain_prefix = if plural_target { "gain " } else { "gains " };
        // "becomes a Dragon with base power and toughness 4/4, flying, and
        // haste" (Bogardan Dragonheart): two or more bare keyword grants after
        // a with-base-P/T type change extend that "with" list.
        if clauses.len() >= 3
            && let Some((first, rest)) = clauses.split_first()
            && first.starts_with("becomes ")
            && first.contains(" with base power and toughness ")
            && !first.contains(',')
            && rest.iter().all(|clause| {
                clause.strip_prefix(shared_gain_prefix).is_some_and(|keyword| {
                    !keyword.contains('"')
                        && !keyword.contains(',')
                        && keyword.split_whitespace().count() <= 2
                })
            })
        {
            let mut items = vec![first.to_string()];
            items.extend(
                rest.iter()
                    .map(|clause| clause[shared_gain_prefix.len()..].to_string()),
            );
            if let Some((last, init)) = items.split_last() {
                return vec![format!("{}, and {last}", init.join(", "))];
            }
        }
        if clauses
            .iter()
            .all(|clause| clause.starts_with(shared_gain_prefix))
        {
            let gained = clauses
                .iter()
                .map(|clause| {
                    clause.granted.clone().unwrap_or_else(|| {
                        GrantedAbilityItem::Plain(clause[shared_gain_prefix.len()..].to_string())
                    })
                })
                .collect::<Vec<_>>();
            return vec![format!(
                "{shared_gain_prefix}{}",
                join_granted_ability_list(&gained)
            )];
        }
    }

    clauses.into_strings()
}

/// One clause of a continuous-effect description, keeping the granted
/// ability a quoted grant names so a shared "gains" list can punctuate it.
struct ContinuousClause {
    text: String,
    granted: Option<GrantedAbilityItem>,
}

impl std::ops::Deref for ContinuousClause {
    type Target = str;

    fn deref(&self) -> &str {
        &self.text
    }
}

#[derive(Default)]
struct ClauseList(Vec<ContinuousClause>);

impl ClauseList {
    fn push(&mut self, text: String) {
        self.0.push(ContinuousClause { text, granted: None });
    }

    /// `verb` granting the quoted ability `item` ("gains \"...\"").
    fn push_grant(&mut self, verb: &str, item: GrantedAbilityItem) {
        self.0.push(ContinuousClause {
            text: format!("{verb} {}", item.standalone()),
            granted: Some(item),
        });
    }

    fn len(&self) -> usize {
        self.0.len()
    }

    fn iter(&self) -> std::slice::Iter<'_, ContinuousClause> {
        self.0.iter()
    }

    fn split_first(&self) -> Option<(&ContinuousClause, &[ContinuousClause])> {
        self.0.split_first()
    }

    /// Replace the first `count` clauses with one combined clause.
    fn replace_leading(&mut self, count: usize, text: String) {
        self.0.splice(..count, [ContinuousClause { text, granted: None }]);
    }

    fn into_strings(self) -> Vec<String> {
        self.0.into_iter().map(|clause| clause.text).collect()
    }
}

struct CreatureSubtypeSettingFold<'a> {
    absorbed: Vec<usize>,
    subtypes: &'a [crate::types::Subtype],
    colors: Option<crate::color::ColorSet>,
    base_pt: Option<(&'a Value, &'a Value)>,
    /// Authored "is a Werewolf" rather than "becomes a Werewolf".
    copular: bool,
}

impl CreatureSubtypeSettingFold<'_> {
    fn describe(&self, plural_target: bool) -> String {
        let mut words: Vec<String> = self.subtypes.iter().map(ToString::to_string).collect();
        if plural_target && let Some(last) = words.last_mut() {
            *last = pluralize_word(last);
        }
        let mut descriptor = words.join(" ");
        if let Some(colors) = self.colors {
            descriptor = format!("{} {descriptor}", describe_token_color_words(colors, true));
        }
        let pt_suffix = self
            .base_pt
            .map(|(power, toughness)| {
                if power.unhinted() == toughness.unhinted()
                    && power.has_surface_hint(ValueSurfaceHint::WhereXIs)
                {
                    return " with base power and toughness X/X".to_string();
                }
                let power_text = describe_value(power);
                let toughness_text = describe_value(toughness);
                if power == toughness && power_text.contains(' ') {
                    format!(" with base power and toughness each equal to {power_text}")
                } else {
                    format!(" with base power and toughness {power_text}/{toughness_text}")
                }
            })
            .unwrap_or_default();
        if plural_target {
            let verb = if self.copular { "are" } else { "become" };
            format!("{verb} {descriptor}{pt_suffix}")
        } else {
            let verb = if self.copular { "is" } else { "becomes" };
            format!(
                "{verb} {}{pt_suffix}",
                with_indefinite_article(&descriptor)
            )
        }
    }
}

fn creature_subtype_setting_fold<'a>(
    effect: &crate::effects::ApplyContinuousEffect,
    modifications: &[&'a crate::continuous::Modification],
) -> Option<CreatureSubtypeSettingFold<'a>> {
    let remove_index = modifications.iter().position(|modification| {
        matches!(
            modification,
            crate::continuous::Modification::RemoveAllSubtypesOfFamily(
                crate::types::SubtypeFamily::Creature
            )
        )
    })?;
    let (add_index, subtypes) =
        modifications
            .iter()
            .enumerate()
            .find_map(|(index, modification)| match modification {
                crate::continuous::Modification::AddSubtypes(subtypes)
                    if !subtypes.is_empty()
                        && subtypes.iter().all(|subtype| subtype.is_creature_type()) =>
                {
                    Some((index, subtypes.as_slice()))
                }
                _ => None,
            })?;
    let mut fold = CreatureSubtypeSettingFold {
        absorbed: vec![remove_index, add_index],
        subtypes,
        colors: None,
        base_pt: None,
        copular: effect.clause_surface == Some(ironsmith_core::ContinuousClauseSurface::Copular),
    };
    for (index, modification) in modifications.iter().enumerate() {
        match modification {
            crate::continuous::Modification::SetColors(colors)
                if fold.colors.is_none() && colors.count() > 0 && colors.count() < 5 =>
            {
                fold.colors = Some(*colors);
                fold.absorbed.push(index);
            }
            crate::continuous::Modification::SetPowerToughness {
                power,
                toughness,
                sublayer: crate::continuous::PtSublayer::Setting,
            } if fold.base_pt.is_none() => {
                fold.base_pt = Some((power, toughness));
                fold.absorbed.push(index);
            }
            // The creature card type is implicit for a creature subject.
            crate::continuous::Modification::SetCardTypes(card_types)
                if card_types.as_slice() == [CardType::Creature]
                    && effect.type_retention_surface.is_none() =>
            {
                fold.absorbed.push(index);
            }
            crate::continuous::Modification::AddCardTypes(card_types) if card_types.is_empty() => {
                fold.absorbed.push(index);
            }
            _ => {}
        }
    }
    Some(fold)
}

/// One entry of a granted or lost ability list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum GrantedAbilityItem {
    /// A keyword or other unquoted entry ("flying", "this ability").
    Plain(String),
    /// A quoted rules sentence. `body` omits the closing period (`period`),
    /// which Oracle prints only on the list's final quoted entry; a nonfinal
    /// entry takes the list's comma inside its closing quotation mark instead
    /// (`"A" and "B."`, `haste, "A," and "B."`).
    Quoted { body: String, period: bool },
}

thread_local! {
    static NONFINAL_QUOTED_GRANT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Render `render`, a conjunct another conjunct follows, so the quoted
/// ability it grants closes without its period ("gains \"When this creature
/// dies, ...\" and has base power and toughness 3/2", Vincent's Limit Break).
pub(crate) fn with_nonfinal_quoted_grant<T>(render: impl FnOnce() -> T) -> T {
    let previous = NONFINAL_QUOTED_GRANT.with(|cell| cell.replace(true));
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            NONFINAL_QUOTED_GRANT.with(|cell| cell.set(self.0));
        }
    }
    let _restore = Restore(previous);
    render()
}

impl GrantedAbilityItem {
    /// A quoted rules sentence rendered with its terminal punctuation.
    pub(super) fn quoted(sentence: &str) -> Self {
        match sentence.strip_suffix('.') {
            Some(body) => Self::Quoted { body: body.to_string(), period: true },
            None => Self::Quoted { body: sentence.to_string(), period: false },
        }
    }

    /// The entry on its own, a quoted sentence keeping its period.
    pub(super) fn standalone(&self) -> String {
        match self {
            Self::Plain(text) => text.clone(),
            Self::Quoted { body, period } => {
                let period = *period && !NONFINAL_QUOTED_GRANT.with(std::cell::Cell::get);
                format!("\"{body}{}\"", if period { "." } else { "" })
            }
        }
    }
}

impl From<String> for GrantedAbilityItem {
    fn from(text: String) -> Self {
        Self::Plain(text)
    }
}

pub(super) fn join_granted_ability_list<T: Clone + Into<GrantedAbilityItem>>(
    parts: &[T],
) -> String {
    let items = parts.iter().cloned().map(Into::into).collect::<Vec<GrantedAbilityItem>>();
    let standalone = items.iter().map(GrantedAbilityItem::standalone).collect::<Vec<_>>();
    if standalone.first().is_some_and(|part| super::super::merge_passes::is_keyword_style_line(part))
        && let Some(list) = render_repeated_keyword_list(&standalone) {
        return format!("\"{list}.\"");
    }
    let Some(last) = items.len().checked_sub(1) else {
        return String::new();
    };
    let mut text = String::new();
    for (index, item) in items.iter().enumerate() {
        if index == last {
            text.push_str(&standalone[index]);
            break;
        }
        // (list comma, rest of the separator)
        let (comma, rest) = if items.len() == 2 {
            (false, " and ")
        } else if index + 1 == last {
            (true, " and ")
        } else {
            (true, " ")
        };
        match item {
            // Oracle closes a nonfinal quoted sentence without its period and
            // puts the list's comma inside the quotation mark.
            GrantedAbilityItem::Quoted { body, .. } => {
                text.push('"');
                text.push_str(body);
                if comma {
                    text.push(',');
                }
                text.push('"');
            }
            GrantedAbilityItem::Plain(plain) => {
                text.push_str(plain);
                if comma {
                    text.push(',');
                }
            }
        }
        text.push_str(rest);
    }
    text
}

pub(crate) fn describe_becomes_aura_enchantment_clause(
    effect: &crate::effects::ApplyContinuousEffect,
) -> Option<String> {
    if effect.condition.is_some() || !matches!(effect.until, Until::Forever) {
        return None;
    }
    let Some(crate::continuous::Modification::AddCardTypes(card_types)) = &effect.modification
    else {
        return None;
    };
    if card_types.as_slice() != [CardType::Enchantment] {
        return None;
    }
    let mut removes_non_enchantment_types = false;
    let mut adds_aura_subtype = false;
    for modification in &effect.additional_modifications {
        match modification {
            crate::continuous::Modification::RemoveCardTypes(card_types) => {
                removes_non_enchantment_types = card_types.contains(&CardType::Artifact)
                    && card_types.contains(&CardType::Battle)
                    && card_types.contains(&CardType::Creature)
                    && card_types.contains(&CardType::Kindred)
                    && card_types.contains(&CardType::Land)
                    && card_types.contains(&CardType::Planeswalker);
            }
            crate::continuous::Modification::AddSubtypes(subtypes) => {
                adds_aura_subtype = subtypes.as_slice() == [Subtype::Aura];
            }
            _ => return None,
        }
    }
    if !removes_non_enchantment_types || !adds_aura_subtype {
        return None;
    }
    let [crate::effects::continuous::RuntimeModification::SetAuraAttachmentFilter(filter)] =
        effect.runtime_modifications.as_slice()
    else {
        return None;
    };
    Some(describe_aura_attachment_filter_inline(filter))
}

/// 'becomes an Aura with "enchant creature put onto the battlefield with
/// Necromancy."': the Aura conversion additionally grants the Enchant ability
/// whose restriction the runtime attachment filter enforces.
fn describe_becomes_aura_with_granted_enchant_clause(
    effect: &crate::effects::ApplyContinuousEffect,
) -> Option<String> {
    let mut granted_enchant = None;
    let mut others = effect.clone();
    others.additional_modifications.retain(|modification| {
        if let crate::continuous::Modification::AddAbility(static_ability) = modification
            && static_ability.id() == crate::static_abilities::StaticAbilityId::Enchant
            && granted_enchant.is_none()
        {
            granted_enchant = Some(static_ability.clone());
            return false;
        }
        true
    });
    let granted_filter = granted_enchant?.enchant_filter()?.clone();
    let [crate::effects::continuous::RuntimeModification::SetAuraAttachmentFilter(filter)] =
        others.runtime_modifications.as_slice()
    else {
        return None;
    };
    if *filter != granted_filter {
        return None;
    }
    describe_becomes_aura_enchantment_clause(&others)
}

pub(crate) fn describe_aura_attachment_filter_inline(
    filter: &crate::object::AuraAttachmentFilter,
) -> String {
    match filter {
        crate::object::AuraAttachmentFilter::Object(filter) => {
            filter.describe().without_article().to_string()
        }
        crate::object::AuraAttachmentFilter::Player(player) => {
            strip_leading_article(&describe_player_filter(player)).to_string()
        }
    }
}

/// The authored copy-exception surface is kept lowercased; the subtypes the
/// exception adds are proper nouns in oracle text ("he's a legendary Human
/// Mercenary Villain creature").
fn recapitalize_copy_exception_subtypes(
    surface: &str,
    modifications: &[crate::continuous::Modification],
) -> String {
    let names: Vec<String> = modifications
        .iter()
        .filter_map(|modification| match modification {
            crate::continuous::Modification::AddSubtypes(subtypes) => Some(subtypes),
            _ => None,
        })
        .flatten()
        .map(|subtype| subtype.to_string())
        .collect();
    if names.is_empty() {
        return surface.to_string();
    }
    surface
        .split(' ')
        .map(|word| {
            let core = word.trim_end_matches(|ch: char| !ch.is_alphanumeric());
            let trail = &word[core.len()..];
            names
                .iter()
                .find(|name| !core.is_empty() && name.eq_ignore_ascii_case(core))
                .map(|name| format!("{name}{trail}"))
                .unwrap_or_else(|| word.to_string())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn describe_copy_exception_tail(
    name_override: &Option<String>,
    name_override_surface: &Option<crate::target::SourceReferenceSurface>,
    add_supertypes: &[crate::types::Supertype],
    preserve_source_abilities: bool,
    additional_modifications: &[crate::continuous::Modification],
) -> Option<String> {
    let mut parts = Vec::new();
    let mut granted_abilities = Vec::new();
    if let Some(name) = name_override.clone().or_else(|| {
        name_override_surface
            .as_ref()
            .map(crate::target::SourceReferenceSurface::display_text)
    }) {
        parts.push(format!("its name is {name}"));
    }
    for supertype in add_supertypes {
        parts.push(format!("it's {} in addition to its other types", supertype));
    }
    for modification in additional_modifications {
        match modification {
            crate::continuous::Modification::RemoveSupertypes(supertypes) => {
                for supertype in supertypes {
                    parts.push(format!("it isn't {}", supertype));
                }
            }
            crate::continuous::Modification::SetPowerToughness {
                power,
                toughness,
                sublayer: crate::continuous::PtSublayer::Setting,
            } => parts.push(format!(
                "it's {}/{}",
                describe_value(power),
                describe_value(toughness)
            )),
            crate::continuous::Modification::AddAbility(ability) => {
                granted_abilities.push(lowercase_first(&ability.display()));
            }
            crate::continuous::Modification::AddAbilityGeneric(ability) => {
                let rendered = describe_inline_ability_with_self_subject(ability, "this creature");
                granted_abilities.push(lowercase_first(&normalize_common_semantic_phrasing(
                    &rendered,
                )));
            }
            _ => {}
        }
    }
    if preserve_source_abilities {
        granted_abilities.push("this ability".to_string());
    }
    if !granted_abilities.is_empty() {
        parts.push(format!("it has {}", join_granted_ability_list(&granted_abilities)));
    }

    match parts.len() {
        0 => None,
        1 => parts.pop(),
        2 => Some(format!("{} and {}", parts[0], parts[1])),
        _ => {
            let last = parts.pop().expect("nonempty parts");
            Some(format!("{}, and {}", parts.join(", "), last))
        }
    }
}

/// The subject that opens `effect`'s clause, with the space that separates
/// it from the verb; nothing when a composer asked for the subject apart
/// from the clause (it is handed back to it).
pub(crate) fn continuous_subject_lead(
    effect: &crate::effects::ApplyContinuousEffect,
    subject: &str,
) -> String {
    clause_leading_part(effect, ClauseLead::Subject, format!("{subject} "))
}

/// A duration that `effect`'s clause states inside its predicate or in its
/// own words (" this turn" in "attacks this turn if able"); nothing when a
/// composer asked for that part apart from the clause (it is handed back to
/// it).
pub(crate) fn continuous_inline_duration(
    effect: &crate::effects::ApplyContinuousEffect,
    duration: &str,
) -> String {
    clause_tail(effect, ClauseTail::InlineDuration, format!(" {duration}"))
}

/// The duration `effect` lasts for, in its standard wording and closing the
/// clause (" until end of turn"); nothing for a permanent effect, or when a
/// composer asked for the duration apart from the clause.
pub(crate) fn continuous_duration_tail(effect: &crate::effects::ApplyContinuousEffect) -> String {
    if matches!(effect.until, Until::Forever) {
        return String::new();
    }
    clause_tail(effect, ClauseTail::Duration, format!(" {}", describe_until(&effect.until)))
}

/// `body` behind `effect`'s duration ("Until end of turn, <body>"); `body`
/// alone, capitalized, when a composer asked for the duration apart from the
/// clause.
pub(crate) fn continuous_leading_duration(
    effect: &crate::effects::ApplyContinuousEffect,
    kind: ClauseTail,
    duration: &str,
    body: &str,
) -> String {
    let duration = clause_tail(effect, kind, duration.to_string());
    if duration.is_empty() {
        capitalize_first(body)
    } else {
        format!("{}, {body}", capitalize_first(&duration))
    }
}

/// The ", where X is <basis>" tail of `effect`'s clause; nothing when a
/// composer asked for it apart from the clause (it is handed back to it).
pub(crate) fn continuous_where_x_tail(
    effect: &crate::effects::ApplyContinuousEffect,
    basis: &str,
) -> String {
    clause_tail(effect, ClauseTail::WhereX, format!(", where X is {basis}"))
}

pub(crate) fn describe_apply_continuous_tail(
    effect: &crate::effects::ApplyContinuousEffect,
) -> Option<String> {
    apply_continuous_tail(effect, None)
}

/// [`describe_apply_continuous_tail`] for the renderer that assembles
/// `effect`'s own clause: a composer may take the duration apart from the
/// clause. `clause_reads_on` says the clause continues past this tail
/// (". It's still a land").
pub(crate) fn apply_continuous_clause_tail(
    effect: &crate::effects::ApplyContinuousEffect,
    clause_reads_on: bool,
) -> Option<String> {
    apply_continuous_tail(effect, Some(clause_reads_on))
}

/// The tail of `effect`'s clause; `own_clause` is `Some(clause_reads_on)`
/// when the caller assembles that clause itself.
fn apply_continuous_tail(
    effect: &crate::effects::ApplyContinuousEffect,
    own_clause: Option<bool>,
) -> Option<String> {
    if effect.condition == Some(Condition::SourceIsTapped)
        && matches!(effect.until, Until::SourceUntaps)
    {
        let duration = format!("for as long as {} remains tapped", crate::compiled_text::source_bound_reference("this source"));
        // A composer may take the duration apart from the clause.
        let duration = match own_clause {
            Some(false) => clause_tail(effect, ClauseTail::Duration, duration),
            Some(true) => clause_tail(effect, ClauseTail::InlineDuration, duration),
            None => duration,
        };
        return (!duration.is_empty()).then_some(duration);
    }

    let mut tail_parts = Vec::new();
    if let Some(condition) = &effect.condition
        && matches!(effect.until, Until::ThisLeavesTheBattlefield)
    {
        tail_parts.push(format!(
            "while {}",
            lowercase_first(&describe_condition(condition))
        ));
    }
    let duration_index = tail_parts.len();
    for runtime in &effect.runtime_modifications {
        if let crate::effects::continuous::RuntimeModification::CopyOf {
            preserve_source_abilities,
            name_override,
            name_override_surface,
            add_supertypes,
            copy_exception_surface,
            ..
        }
        | crate::effects::continuous::RuntimeModification::CopyOfWithAbilities {
            preserve_source_abilities,
            name_override,
            name_override_surface,
            add_supertypes,
            copy_exception_surface,
            ..
        } = runtime
            && let Some(exception_tail) = copy_exception_surface
                .as_deref()
                .map(|surface| {
                    recapitalize_copy_exception_subtypes(surface, &effect.additional_modifications)
                })
                .or_else(|| {
                let mut display_modifications = effect.additional_modifications.clone();
                if let crate::effects::continuous::RuntimeModification::CopyOfWithAbilities {
                    abilities,
                    ..
                } = runtime
                {
                    display_modifications.extend(abilities.iter().cloned().map(|ability| {
                        match ability.kind {
                            crate::ability::AbilityKind::Static(ability) => {
                                crate::continuous::Modification::AddAbility(ability)
                            }
                            _ => crate::continuous::Modification::AddAbilityGeneric(ability),
                        }
                    }));
                }
                describe_copy_exception_tail(
                    name_override,
                    name_override_surface,
                    add_supertypes,
                    *preserve_source_abilities,
                    &display_modifications,
                )
            })
        {
            tail_parts.push(format!("except {exception_tail}"));
        }
    }
    if !matches!(effect.until, Until::Forever) {
        let duration = describe_until(&effect.until);
        // A composer may take the duration apart from the clause; the copy
        // exceptions read on past it.
        let duration = match own_clause {
            Some(clause_reads_on) => clause_tail(
                effect,
                if clause_reads_on || tail_parts.len() > duration_index {
                    ClauseTail::InlineDuration
                } else {
                    ClauseTail::Duration
                },
                duration,
            ),
            None => duration,
        };
        if !duration.is_empty() {
            tail_parts.insert(duration_index, duration);
        }
    }
    if tail_parts.is_empty() {
        None
    } else {
        Some(tail_parts.join(", "))
    }
}

/// The authored where-X basis of a negated "-X" modifier.
fn negated_where_x_inner(value: &Value) -> Option<&Value> {
    let Value::Scaled(inner, -1) = value.unhinted() else {
        return None;
    };
    inner
        .has_surface_hint(ValueSurfaceHint::WhereXIs)
        .then_some(inner.as_ref())
}

pub(crate) fn apply_continuous_preserves_source_abilities(
    effect: &crate::effects::ApplyContinuousEffect,
) -> bool {
    effect.runtime_modifications.iter().any(|runtime| {
        matches!(
            runtime,
            crate::effects::continuous::RuntimeModification::CopyOf {
                preserve_source_abilities: true,
                ..
            } | crate::effects::continuous::RuntimeModification::CopyOfWithAbilities {
                preserve_source_abilities: true,
                ..
            }
        )
    })
}

pub(crate) fn describe_doesnt_untap_apply_continuous_effect(
    effect: &crate::effects::ApplyContinuousEffect,
    target: &str,
    plural_target: bool,
) -> Option<String> {
    if !matches!(
        effect.modification.as_ref(),
        Some(crate::continuous::Modification::Restriction(restriction))
                if restriction.kind() == crate::continuous::RestrictionKind::DoesntUntap
    ) || !effect.additional_modifications.is_empty()
        || !effect.runtime_modifications.is_empty()
    {
        return None;
    }

    // "Tap target creature. It doesn't untap during its controller's untap
    // step ..." (Deserter's Quarters): the lock names the one tapped target.
    let single_tagged_target = matches!(
        &effect.target,
        crate::continuous::EffectTarget::Filter(filter)
            if matches!(filter.tagged_constraints.as_slice(), [constraint]
                if constraint.relation == TaggedOpbjectRelation::IsTaggedObject
                    && declared_tag_is_single_target(constraint.tag.as_str()))
                && {
                    let mut rest = filter.clone();
                    rest.tagged_constraints.clear();
                    rest == ObjectFilter::default()
                }
    );
    let plural_target = plural_target && !single_tagged_target;
    let target = if single_tagged_target
        || (target == "permanent" && matches!(effect.target_spec, Some(ChooseSpec::Tagged(_))))
    {
        "it"
    } else {
        target
    };
    let subject = continuous_subject_lead(effect, target);
    let mut text = if plural_target {
        format!("{subject}don't untap during their controllers' untap steps")
    } else {
        format!("{subject}doesn't untap during its controller's untap step")
    };
    if let Some(tail) = apply_continuous_clause_tail(effect, false) {
        text.push(' ');
        text.push_str(&tail);
    }
    Some(normalize_each_other_continuous_subject(text))
}

pub(crate) fn choose_spec_land_filter(spec: &ChooseSpec) -> Option<&ObjectFilter> {
    match spec.base() {
        ChooseSpec::Object(filter) | ChooseSpec::All(filter) => {
            object_filter_is_land_kind(filter).then_some(filter)
        }
        _ => None,
    }
}

pub(crate) fn object_filter_is_land_kind(filter: &ObjectFilter) -> bool {
    filter.card_types.contains(&CardType::Land)
        || filter.subtypes.iter().any(Subtype::is_land_subtype)
}

pub(crate) fn choose_spec_prefers_land_addition_surface(
    spec: &ChooseSpec,
    dynamic_equal_pt: bool,
    plural_target: bool,
) -> bool {
    let ChooseSpec::Object(filter) = spec.base() else {
        return false;
    };
    filter.card_types.is_empty()
        && filter.controller.is_none()
        && filter.owner.is_none()
        && filter.subtypes.iter().any(Subtype::is_land_subtype)
        && (dynamic_equal_pt || plural_target)
}

pub(crate) fn choose_spec_guarantees_artifact(spec: &ChooseSpec) -> bool {
    match spec {
        ChooseSpec::SurfaceHinted { spec, hints } => {
            hints.iter().any(|hint| {
                matches!(
                    hint,
                    crate::target::ChooseSpecSurfaceHint::SourceReference(
                        crate::target::SourceReferenceSurface::ThisPermanentType(text)
                    ) if source_reference_guarantees_artifact(text)
                )
            }) || choose_spec_guarantees_artifact(spec)
        }
        ChooseSpec::Target(inner)
        | ChooseSpec::WithCount(inner, _)
        | ChooseSpec::WithCountValue(inner, _, _) => choose_spec_guarantees_artifact(inner),
        ChooseSpec::Object(filter) | ChooseSpec::All(filter) => {
            filter.card_types.contains(&CardType::Artifact)
                && !filter.excluded_card_types.contains(&CardType::Artifact)
        }
        _ => false,
    }
}

fn source_reference_guarantees_artifact(text: &str) -> bool {
    let normalized = text.trim().to_ascii_lowercase();
    let noun = normalized
        .strip_prefix("this ")
        .unwrap_or(&normalized);
    noun == "artifact"
        || crate::types::SubtypeFamily::Artifact
            .all_subtypes()
            .iter()
            .any(|subtype| subtype.to_string().eq_ignore_ascii_case(noun))
}

pub(crate) fn plural_non_target_land_animation_target(
    effect: &crate::effects::ApplyContinuousEffect,
) -> Option<String> {
    if !matches!(effect.target, crate::continuous::EffectTarget::Filter(_)) {
        return None;
    }
    let Some(ChooseSpec::Object(filter)) = &effect.target_spec else {
        return None;
    };
    if !object_filter_is_land_kind(filter) {
        return None;
    }
    if filter.tagged_constraints.iter().any(|constraint| {
        constraint.relation == TaggedOpbjectRelation::IsTaggedObject
            && (matches!(constraint.tag.as_str(), "enchanted" | "equipped" | "fortified")
                // Kitesail Larcenist: the per-player chosen set, not every
                // permanent.
                || constraint.tag.as_str()
                    == effect_text_shared::ABILITY_CONTROLLER_TARGET_CHOICE_TAG)
    }) {
        return None;
    }

    let description = filter.description();
    let rest = strip_leading_article(&description).trim();
    if rest.is_empty() {
        return None;
    }
    Some(format!("all {}", pluralize_noun_phrase(rest)))
}

pub(crate) fn describe_apply_continuous_animation_effect(
    effect: &crate::effects::ApplyContinuousEffect,
    target: &str,
    plural_target: bool,
) -> Option<String> {
    describe_apply_continuous_animation_effect_with_returned_subject(
        effect,
        target,
        plural_target,
        None,
    )
}

fn fixed_pt_indefinite_article(power: &Value) -> Option<&'static str> {
    let Value::Fixed(power) = power.unhinted() else {
        return None;
    };
    number_word(*power)?;
    // `one` begins with a vowel letter but a consonant sound. The rendered
    // P/T remains numeric, so preserve the spoken article distinction between
    // `a 1/1` and `an 8/8`.
    // Only "eight", "eleven", "eighteen" and the eighties start with a vowel
    // sound.
    let starts_with_vowel_sound = matches!(*power, 8 | 11 | 18 | 80..=89);
    Some(if starts_with_vowel_sound { "an" } else { "a" })
}

fn exact_tagged_filter_has_prefix(filter: &ObjectFilter, role: crate::tag::TagRole) -> bool {
    let [constraint] = filter.tagged_constraints.as_slice() else {
        return false;
    };
    if constraint.relation != TaggedOpbjectRelation::IsTaggedObject
        || !constraint.tag.kind().is_result_of(role)
    {
        return false;
    }
    let mut remainder = filter.clone();
    remainder.tagged_constraints.clear();
    remainder == ObjectFilter::default()
}

fn choose_spec_is_returned_result_set(spec: &ChooseSpec) -> bool {
    match spec.base() {
        ChooseSpec::Tagged(_) => false,
        ChooseSpec::Object(filter) => {
            if filter.any_of.is_empty() {
                return exact_tagged_filter_has_prefix(filter, crate::tag::TagRole::Returned);
            }
            let mut remainder = filter.clone();
            let branches = std::mem::take(&mut remainder.any_of);
            remainder == ObjectFilter::default()
                && branches
                    .iter()
                    .all(|branch| exact_tagged_filter_has_prefix(branch, crate::tag::TagRole::Returned))
        }
        _ => false,
    }
}

fn object_result_tag(tag: &TagKey) -> bool {
    [crate::tag::TagRole::Returned, crate::tag::TagRole::Moved, crate::tag::TagRole::Created]
        .iter()
        .any(|role| tag.kind().is_result_of(*role))
}

fn exact_object_result_filter(filter: &ObjectFilter) -> bool {
    let [constraint] = filter.tagged_constraints.as_slice() else {
        return false;
    };
    if constraint.relation != TaggedOpbjectRelation::IsTaggedObject
        || !object_result_tag(&constraint.tag)
    {
        return false;
    }
    let mut remainder = filter.clone();
    remainder.tagged_constraints.clear();
    remainder == ObjectFilter::default()
}

fn choose_spec_is_object_result_set(spec: &ChooseSpec) -> bool {
    match spec.base() {
        ChooseSpec::Tagged(tag) => object_result_tag(tag),
        ChooseSpec::Object(filter) => {
            if filter.any_of.is_empty() {
                return exact_object_result_filter(filter);
            }
            let mut remainder = filter.clone();
            let branches = std::mem::take(&mut remainder.any_of);
            remainder == ObjectFilter::default() && branches.iter().all(exact_object_result_filter)
        }
        _ => false,
    }
}

pub(crate) fn describe_returned_object_animation_effect(
    effect: &crate::effects::ApplyContinuousEffect,
    returned_collection_is_plural: bool,
) -> Option<String> {
    let (target, plural_target) =
        if effect.set_quantifier_surface == Some(ironsmith_core::SetQuantifierSurface::They) {
            ("They", true)
        } else if returned_collection_is_plural {
            ("each of them", false)
        } else {
            ("it", false)
        };
    describe_apply_continuous_animation_effect_with_returned_subject(
        effect,
        target,
        plural_target,
        Some((target, plural_target)),
    )
}

fn describe_apply_continuous_animation_effect_with_returned_subject(
    effect: &crate::effects::ApplyContinuousEffect,
    target: &str,
    plural_target: bool,
    returned_subject: Option<(&str, bool)>,
) -> Option<String> {
    let (card_types, replaces_other_types) = match &effect.modification {
        Some(crate::continuous::Modification::AddCardTypes(card_types)) => (card_types, false),
        Some(crate::continuous::Modification::SetCardTypes(card_types)) => (card_types, true),
        _ => return None,
    };
    let removes_all_abilities = !effect.runtime_modifications.is_empty()
        && effect.runtime_modifications.iter().all(|modification| {
            matches!(
                modification,
                crate::effects::continuous::RuntimeModification::RemoveAllAbilities
            )
        });
    let is_creature_template = card_types.contains(&CardType::Creature);
    // "it becomes a Vehicle artifact ... and "... this Vehicle deals damage
    // ..."" (Captain Rex Nebula): an animation into a Vehicle names its
    // granted abilities' source by that subtype.
    let becomes_vehicle = effect.additional_modifications.iter().any(|modification| {
        matches!(
            modification,
            crate::continuous::Modification::AddSubtypes(subtypes)
                if subtypes.contains(&crate::types::Subtype::Vehicle)
        )
    });
    let granted_self_subject = if is_creature_template {
        "this creature"
    } else if becomes_vehicle {
        "this Vehicle"
    } else if card_types.contains(&CardType::Artifact) {
        "this artifact"
    } else {
        "this permanent"
    };
    // A pure subtype/color addition authored "in addition to its other
    // colors and types" still reads as one animation sentence.
    // A bare subtype addition ("It's a Spirit in addition to its other
    // types") keeps the plain pronoun clause.
    let authored_addition = effect.type_retention_surface.is_some()
        && effect.additional_modifications.iter().any(|modification| {
            matches!(modification, crate::continuous::Modification::AddSubtypes(_))
        })
        && effect.additional_modifications.iter().any(|modification| {
            matches!(modification, crate::continuous::Modification::AddColors(_))
        });
    if (card_types.is_empty() && !authored_addition)
        || (!effect.runtime_modifications.is_empty() && !removes_all_abilities)
    {
        return None;
    }
    let mut removes_other_abilities = false;
    let mut name_override = None;
    let mut supertypes = Vec::new();

    let mut power = None;
    let mut toughness = None;
    let mut colors = None;
    let mut preserves_other_colors = false;
    let mut subtypes = Vec::new();
    let mut ability_text: Vec<GrantedAbilityItem> = Vec::new();
    let mut has_quoted_generic_ability = false;
    let mut has_conditioned_quoted_ability = false;
    for modification in &effect.additional_modifications {
        match modification {
            crate::continuous::Modification::SetName(name) => name_override = Some(name),
            crate::continuous::Modification::AddSupertypes(types) => {
                supertypes.extend(types.iter().copied())
            }
            crate::continuous::Modification::SetPowerToughness {
                power: candidate_power,
                toughness: candidate_toughness,
                sublayer,
            } if *sublayer == crate::continuous::PtSublayer::Setting => {
                power = Some(candidate_power);
                toughness = Some(candidate_toughness);
            }
            crate::continuous::Modification::SetColors(candidate_colors) => {
                colors = Some(*candidate_colors);
            }
            crate::continuous::Modification::AddColors(candidate_colors) => {
                colors = Some(*candidate_colors);
                preserves_other_colors = true;
            }
            crate::continuous::Modification::AddSubtypes(candidate_subtypes) => {
                subtypes.extend(candidate_subtypes.iter().copied());
            }
            crate::continuous::Modification::RemoveAllSubtypesOfFamily(_) => {}
            crate::continuous::Modification::RemoveAllAbilities => {
                removes_other_abilities = true;
            }
            crate::continuous::Modification::AddAllSubtypesOfFamily(
                crate::types::SubtypeFamily::Creature,
            ) => {
                ability_text.push(GrantedAbilityItem::Plain("all creature types".to_string()));
            }
            crate::continuous::Modification::AddAbility(ability)
                if ability.id()
                    == crate::static_abilities::StaticAbilityId::GrantObjectAbilityForFilter
                    && !ability.source_granted_inline_abilities().is_empty() =>
            {
                has_quoted_generic_ability = true;
                has_conditioned_quoted_ability = ability.granted_inline_condition().is_some()
                    || ability.compiled_model().is_some_and(|model| {
                        matches!(
                            &model.payload,
                            ironsmith_core::StaticAbilityPayload::Conditional { .. }
                        ) || matches!(
                            &model.payload,
                            ironsmith_core::StaticAbilityPayload::GrantObjectAbilityForFilter(grant)
                                if grant.condition.is_some()
                        )
                    });
                let mut rendered = capitalize_first(&describe_static_ability_with_subject(
                    ability,
                    granted_self_subject,
                ));
                if !rendered.ends_with('.') && !rendered.ends_with('!') && !rendered.ends_with('?')
                {
                    rendered.push('.');
                }
                ability_text.push(GrantedAbilityItem::quoted(&rendered));
            }
            crate::continuous::Modification::AddAbility(ability) => {
                let is_conditioned = ability.granted_inline_condition().is_some()
                    || ability
                        .compiled_model()
                        .is_some_and(|model| match &model.payload {
                            ironsmith_core::StaticAbilityPayload::Conditional { .. } => true,
                            ironsmith_core::StaticAbilityPayload::GrantObjectAbilityForFilter(
                                grant,
                            ) => grant.condition.is_some(),
                            _ => false,
                        });
                if ability.is_keyword() && !is_conditioned {
                    ability_text.push(GrantedAbilityItem::Plain(lowercase_first(&ability.display())));
                } else {
                    has_quoted_generic_ability = true;
                    has_conditioned_quoted_ability |= is_conditioned;
                    let mut rendered = capitalize_first(ability.display().trim());
                    if !rendered.ends_with('.')
                        && !rendered.ends_with('!')
                        && !rendered.ends_with('?')
                    {
                        rendered.push('.');
                    }
                    ability_text.push(GrantedAbilityItem::quoted(&rendered));
                }
            }
            // "gains vigilance, trample, and melee" (Vivien's Stampede): a
            // keyword trigger carried by the generic model reads as its
            // keyword, not a quoted ability.
            crate::continuous::Modification::AddAbilityGeneric(ability)
                if matches!(&ability.kind, crate::ability::AbilityKind::Triggered(_))
                    && describe_keyword_ability(ability)
                        .is_some_and(|keyword| !keyword.trim_end_matches('.').contains(' ')) =>
            {
                let keyword = describe_keyword_ability(ability).unwrap_or_default();
                ability_text.push(GrantedAbilityItem::Plain(lowercase_first(
                    keyword.trim_end_matches('.'),
                )));
            }
            // "it becomes a Vehicle artifact ... and it gains crew 2" (Captain
            // Rex Nebula): a granted crew activation is the Crew keyword
            // (CR 702.122a), not a quoted ability.
            crate::continuous::Modification::AddAbilityGeneric(ability)
                if matches!(
                    &ability.kind,
                    crate::ability::AbilityKind::Activated(activated)
                        if describe_structural_crew_keyword(activated).is_some()
                ) =>
            {
                if let crate::ability::AbilityKind::Activated(activated) = &ability.kind
                    && let Some(crew) = describe_structural_crew_keyword(activated)
                {
                    ability_text.push(GrantedAbilityItem::Plain(lowercase_first(&crew)));
                }
            }
            crate::continuous::Modification::AddAbilityGeneric(ability) => {
                // A bare keyword is quoted only because it travels through the
                // generic ability model; it is still a clause fragment, so its
                // duration stays at the end. Sentence-shaped granted abilities
                // retain the leading-duration form used to keep punctuation
                // inside their quotes coherent.
                has_quoted_generic_ability = !matches!(
                    &ability.kind,
                    crate::ability::AbilityKind::Static(static_ability)
                        if static_ability.is_keyword()
                );
                // The trigger matcher names the recipient as the grant does
                // ("Whenever this Vehicle deals damage", Captain Rex Nebula).
                let mut rendered = capitalize_first(
                    &ironsmith_core::filter_model::with_granted_ability_self_subject(
                        granted_self_subject,
                        || describe_inline_ability_with_self_subject(ability, granted_self_subject),
                    ),
                );
                if !rendered.ends_with('.') && !rendered.ends_with('!') && !rendered.ends_with('?')
                {
                    rendered.push('.');
                }
                ability_text.push(GrantedAbilityItem::quoted(&rendered));
            }
            _ => return None,
        }
    }

    let authored_plural_result_animation = effect.until == Until::Forever
        && effect.set_quantifier_surface == Some(ironsmith_core::SetQuantifierSurface::They)
        && effect
            .target_spec
            .as_ref()
            .is_some_and(choose_spec_is_object_result_set);
    // A permanent just turned face down takes its stated face-down
    // characteristics ("It's a 2/2 Cyberman artifact creature"); it does not
    // become something.
    let face_down_result_animation = effect.until == Until::Forever
        && effect.target_spec.as_ref().is_some_and(|spec| match spec.base() {
            ChooseSpec::Tagged(tag) => tag.kind().is_result_of(crate::tag::TagRole::TurnedFaceDown),
            ChooseSpec::Object(filter) => {
                exact_tagged_filter_has_prefix(filter, crate::tag::TagRole::TurnedFaceDown)
            }
            _ => false,
        });
    let returned_permanent_animation = returned_subject.is_some()
        || face_down_result_animation
        || authored_plural_result_animation
        || (effect.until == Until::Forever
            && effect
                .target_spec
                .as_ref()
                .is_some_and(choose_spec_is_returned_result_set));
    let returned_artifact_creature_animation = is_creature_template
        && returned_permanent_animation
        && !replaces_other_types
        && effect.type_retention_surface.is_none()
        && card_types.contains(&CardType::Artifact);
    let explicitly_still_a_land = matches!(
        effect.type_retention_surface,
        Some(
            ironsmith_core::TypeRetentionSurface::StillALand
                | ironsmith_core::TypeRetentionSurface::StillASubtypedLand(_)
        )
    );
    let explicitly_still_card_type = match effect.type_retention_surface {
        Some(
            ironsmith_core::TypeRetentionSurface::StillACardType(card_type)
            | ironsmith_core::TypeRetentionSurface::StillACardTypeSentence(card_type),
        ) => Some(card_type),
        _ => None,
    };
    let still_card_type_sentence = matches!(
        effect.type_retention_surface,
        Some(ironsmith_core::TypeRetentionSurface::StillACardTypeSentence(_))
    );
    let explicitly_in_addition = matches!(
        effect.type_retention_surface,
        Some(
            ironsmith_core::TypeRetentionSurface::InAdditionToOtherTypes
                | ironsmith_core::TypeRetentionSurface::InAdditionToOtherTypesImplicitCreature
        )
    );
    let omit_creature_type_noun = matches!(
        effect.type_retention_surface,
        Some(ironsmith_core::TypeRetentionSurface::InAdditionToOtherTypesImplicitCreature)
    );
    let preserves_land_types = !replaces_other_types
        && (explicitly_still_a_land
            || effect
                .target_spec
                .as_ref()
                .and_then(choose_spec_land_filter)
                .is_some());
    let (target_text, plural_target) = if let Some((target_text, plural_target)) = returned_subject
    {
        (target_text.to_string(), plural_target)
    } else if face_down_result_animation {
        if effect.set_quantifier_surface == Some(ironsmith_core::SetQuantifierSurface::They) {
            ("They".to_string(), true)
        } else {
            (target.to_string(), plural_target)
        }
    } else if let Some(target_text) = plural_non_target_land_animation_target(effect) {
        (target_text, true)
    } else if effect.set_quantifier_surface == Some(ironsmith_core::SetQuantifierSurface::They) {
        ("They".to_string(), true)
    } else if returned_artifact_creature_animation {
        ("they".to_string(), true)
    } else if returned_permanent_animation
        && effect.set_quantifier_surface == Some(ironsmith_core::SetQuantifierSurface::Each)
    {
        // "Each of them is a 1/1 Spirit with flying in addition to its
        // other types." (Storm of Souls)
        ("each of them".to_string(), false)
    } else if returned_permanent_animation {
        ("those permanents".to_string(), true)
    } else {
        (target.to_string(), plural_target)
    };

    let mut descriptor = Vec::new();
    descriptor.extend(
        supertypes
            .iter()
            .map(|supertype| supertype.to_string().to_lowercase()),
    );
    if let Some(colors) = colors {
        descriptor.push(describe_token_color_words(colors, true));
    }
    if !subtypes.is_empty() {
        descriptor.push(
            subtypes
                .iter()
                .map(std::string::ToString::to_string)
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    let adds_named_types = !subtypes.is_empty();
    let extra_card_types = card_types
        .iter()
        .copied()
        .filter(|card_type| *card_type != CardType::Creature)
        .map(|card_type| describe_card_type_word_local(card_type).to_string())
        .collect::<Vec<_>>();
    if !extra_card_types.is_empty() {
        descriptor.push(extra_card_types.join(" "));
    }
    let adds_named_types = adds_named_types || !extra_card_types.is_empty();
    // A creature that becomes a named creature type keeps its card type
    // implicitly in oracle ("this creature becomes a Spirit Warrior"); the
    // explicit noun only survives when the type actually changes ("this land
    // becomes a 3/3 Elemental creature") or no subtype names the new form.
    // A mixed-type subject ("target creature or land you control") can be a
    // noncreature, so the noun stays. A bare pronoun keeps the noun when the
    // effect carries a type-retention surface (land animation: "Untap target
    // land. It becomes a 5/5 Elemental creature. It's still a land"); without
    // one it back-refers to a creature named in the same sentence ("put a
    // flying counter on it and it becomes a Spirit Warrior Angel ...").
    // "this source" is NOT safe here: enchantment self-animations (the
    // Hidden/Opal cycles) pass it too, and those keep the creature noun.
    let target_lower = target_text.to_ascii_lowercase();
    // "this permanent" is the compound joiner's source-reference surface
    // (put-a-counter-and-becomes); enchantment self-animations pass their
    // typed noun ("this enchantment") and keep the creature noun via the
    // exclusion list below. "this source" is NOT safe here — real
    // Hidden-family lines still pass it and keep their noun.
    let pronoun_creature_backref =
        matches!(target_lower.as_str(), "it" | "this" | "this permanent")
            && effect.type_retention_surface.is_none()
            && !preserves_land_types;
    let redundant_creature_noun = name_override.is_none()
        && !subtypes.is_empty()
        && extra_card_types.is_empty()
        && (target_lower.contains("creature") || pronoun_creature_backref)
        && (pronoun_creature_backref
            || ![
                "land",
                "artifact",
                "enchantment",
                "planeswalker",
                "permanent",
            ]
            .iter()
            .any(|noun| target_lower.contains(noun)));
    if is_creature_template && !omit_creature_type_noun && !redundant_creature_noun {
        descriptor.push(if plural_target {
            "creatures".to_string()
        } else {
            "creature".to_string()
        });
    }

    let noun_phrase = descriptor
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let dynamic_equal_pt = if let (Some(power), Some(toughness)) = (power, toughness) {
        power == toughness && !matches!(power, Value::Fixed(_))
    } else {
        false
    };
    let dynamic_equal_pt_uses_mana_value =
        if let (Some(power), Some(toughness)) = (power, toughness) {
            power == toughness
                && matches!(power.unhinted(), Value::ManaValueOf(_))
                && !power.has_surface_hint(ValueSurfaceHint::WhereXIs)
        } else {
            false
        };
    let dynamic_equal_pt_uses_explicit_value =
        if let (Some(power), Some(toughness)) = (power, toughness) {
            power == toughness
                && !matches!(power, Value::Fixed(_))
                && !matches!(power.unhinted(), Value::X | Value::ManaValueOf(_))
                && !power.has_surface_hint(ValueSurfaceHint::WhereXIs)
        } else {
            false
        };
    let pt_where_clause = if let (Some(power), _) = (power, toughness) {
        (dynamic_equal_pt
            && !dynamic_equal_pt_uses_mana_value
            && power.has_surface_hint(ValueSurfaceHint::WhereXIs))
        .then(|| describe_value(power))
    } else {
        None
    };
    let returned_copula = if plural_target && target_text != "each of them" {
        "are"
    } else {
        "is"
    };
    // Face-down characteristics and a returned result's characteristics use
    // the contracted pronoun copula ("It's a 2/2 ...", "They're 2/2 ...").
    // Only the copula contracts: "becomes" keeps the bare pronoun ("It
    // becomes a land named Moon", Princess Yue).
    let contracted_subject = if face_down_result_animation
        || (returned_permanent_animation && !plural_target)
        || returned_artifact_creature_animation
    {
        match target_text.to_ascii_lowercase().as_str() {
            "it" => Some(format!("{target_text}'s")),
            "they" => Some(format!("{target_text}'re")),
            _ => None,
        }
    } else {
        None
    };
    let subject_copula = contracted_subject
        .clone()
        .unwrap_or_else(|| format!("{target_text} {returned_copula}"));
    // A face-down result names its subject contracted throughout.
    let target_text = match contracted_subject {
        Some(contracted) if face_down_result_animation => contracted,
        _ => target_text,
    };
    // The subject of a "becomes" clause, which a composer may take apart
    // from the clause.
    let subject_withheld = std::cell::Cell::new(false);
    let becomes_subject = || {
        let lead = continuous_subject_lead(effect, &target_text);
        subject_withheld.set(lead.is_empty());
        lead
    };
    let leading_pt_surface = matches!(
        effect.animation_pt_surface,
        Some(ironsmith_core::AnimationPtSurface::LeadingPowerToughness)
    );
    let explicit_base_pt_surface = matches!(
        effect.animation_pt_surface,
        Some(ironsmith_core::AnimationPtSurface::ExplicitBasePowerToughness)
    );

    // How the type phrase states the animated object's base power and
    // toughness, which decides how granted abilities join it.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum BasePtPhrase {
        /// Not at all, or as a leading "P/T".
        Unstated,
        /// "with base power and toughness each equal to <value>".
        EachEqualTo,
        /// "with base power and toughness P/T".
        Pair,
    }
    let base_pt_phrase = if power.is_some() && toughness.is_some() {
        if dynamic_equal_pt_uses_mana_value {
            if explicit_base_pt_surface { BasePtPhrase::EachEqualTo } else { BasePtPhrase::Unstated }
        } else if dynamic_equal_pt_uses_explicit_value {
            BasePtPhrase::EachEqualTo
        } else if returned_permanent_animation
            || leading_pt_surface
            || (dynamic_equal_pt && !explicit_base_pt_surface)
        {
            BasePtPhrase::Unstated
        } else {
            BasePtPhrase::Pair
        }
    } else {
        BasePtPhrase::Unstated
    };

    let mut text = if let (Some(power), Some(toughness)) = (power, toughness) {
        if dynamic_equal_pt_uses_mana_value {
            let pt_noun_phrase = if explicit_base_pt_surface {
                format!(
                    "{noun_phrase} with base power and toughness each equal to {}",
                    describe_value(power)
                )
            } else {
                format!(
                    "{noun_phrase} with power and toughness each equal to {}",
                    describe_value(power)
                )
            };
            if returned_permanent_animation {
                let pt_noun_phrase = if plural_target {
                    pt_noun_phrase
                } else {
                    with_indefinite_article(&pt_noun_phrase)
                };
                format!("{subject_copula} {pt_noun_phrase}")
            } else if plural_target {
                format!("{}become {pt_noun_phrase}", becomes_subject())
            } else {
                format!(
                    "{}becomes {}",
                    becomes_subject(),
                    with_indefinite_article(&pt_noun_phrase)
                )
            }
        } else if dynamic_equal_pt_uses_explicit_value {
            let pt_noun_phrase = format!(
                "{noun_phrase} with base power and toughness each equal to {}",
                describe_value(power)
            );
            if returned_permanent_animation {
                let pt_noun_phrase = if plural_target {
                    pt_noun_phrase
                } else {
                    with_indefinite_article(&pt_noun_phrase)
                };
                format!("{subject_copula} {pt_noun_phrase}")
            } else if plural_target {
                format!("{}become {pt_noun_phrase}", becomes_subject())
            } else {
                format!(
                    "{}becomes {}",
                    becomes_subject(),
                    with_indefinite_article(&pt_noun_phrase)
                )
            }
        } else {
            let pt = if dynamic_equal_pt {
                "X/X".to_string()
            } else {
                format!("{}/{}", describe_value(power), describe_value(toughness))
            };
            // Supertypes lead the P/T: "a legendary 8/12 Spirit creature".
            let supertype_words = supertypes
                .iter()
                .map(|supertype| supertype.to_string().to_lowercase())
                .collect::<Vec<_>>()
                .join(" ");
            let supertype_led = (!supertype_words.is_empty())
                .then(|| noun_phrase.strip_prefix(&format!("{supertype_words} ")))
                .flatten();
            let pt_noun_phrase = if returned_permanent_animation
                || leading_pt_surface
                || (dynamic_equal_pt && !explicit_base_pt_surface)
            {
                match supertype_led {
                    Some(rest) => format!("{supertype_words} {pt} {rest}"),
                    None => format!("{pt} {noun_phrase}"),
                }
            } else {
                format!("{noun_phrase} with base power and toughness {pt}")
            };
            if returned_permanent_animation {
                let pt_noun_phrase = if plural_target {
                    pt_noun_phrase
                } else {
                    fixed_pt_indefinite_article(power)
                        .map(|article| format!("{article} {pt_noun_phrase}"))
                        .unwrap_or_else(|| with_indefinite_article(&pt_noun_phrase))
                };
                format!("{subject_copula} {pt_noun_phrase}")
            } else if plural_target {
                format!("{}become {pt_noun_phrase}", becomes_subject())
            } else {
                let singular_noun_phrase = if leading_pt_surface && supertype_led.is_none() {
                    fixed_pt_indefinite_article(power)
                        .map(|article| format!("{article} {pt_noun_phrase}"))
                        .unwrap_or_else(|| with_indefinite_article(&pt_noun_phrase))
                } else {
                    with_indefinite_article(&pt_noun_phrase)
                };
                format!("{}becomes {singular_noun_phrase}", becomes_subject())
            }
        }
    } else if power.is_none() && toughness.is_none() {
        if plural_target {
            // A plural set becomes plural subtypes: "They become black
            // Zombies", "become blue Illusions".
            // "become Treasure artifacts" (Kitesail Larcenist): a trailing
            // card-type noun after a subtype pluralizes like the subtype.
            let last_word = noun_phrase.rsplit(' ').next().unwrap_or_default();
            let ends_with_subtype = last_word
                .chars()
                .next()
                .is_some_and(|first| first.is_ascii_uppercase())
                || (noun_phrase.contains(' ')
                    && noun_phrase
                        .chars()
                        .next()
                        .is_some_and(|first| first.is_ascii_uppercase())
                    && matches!(last_word, "artifact" | "creature" | "enchantment" | "land"));
            let noun_phrase = if ends_with_subtype {
                pluralize_noun_phrase(&noun_phrase)
            } else {
                noun_phrase.clone()
            };
            if face_down_result_animation {
                // "They're Forest lands": the face-down result copula.
                format!("{subject_copula} {noun_phrase}")
            } else {
                format!("{}become {noun_phrase}", becomes_subject())
            }
        } else if face_down_result_animation {
            // "It's a Forest land." (Yedora, Grave Gardener): a face-down
            // result states its characteristics with the contracted copula.
            format!(
                "{subject_copula} {}",
                with_indefinite_article(&noun_phrase)
            )
        } else {
            format!(
                "{}becomes {}",
                becomes_subject(),
                with_indefinite_article(&noun_phrase)
            )
        }
    } else {
        return None;
    };
    if let Some(name) = name_override {
        text.push_str(&format!(" named {}", capitalize_first(name)));
    }
    if removes_all_abilities {
        text.push_str(if plural_target {
            " and lose all abilities"
        } else {
            " and loses all abilities"
        });
    }
    if !ability_text.is_empty() {
        // "with base power and toughness each equal to its mana value, and
        // it gains crew 2 and ..." (Captain Rex Nebula): after an open-ended
        // "each equal to <value>" phrase the granted abilities start their own
        // clause, so they cannot be read as part of the value.
        let ability_connector = match base_pt_phrase {
            BasePtPhrase::EachEqualTo if !returned_permanent_animation => {
                if plural_target { ", and they gain " } else { ", and it gains " }
            }
            BasePtPhrase::EachEqualTo | BasePtPhrase::Pair => " and ",
            BasePtPhrase::Unstated => " with ",
        };
        text.push_str(ability_connector);
        // Oracle closes only the final quoted ability of a list with its
        // period: `with "... mana cost" and "If ... anywhere else."`.
        text.push_str(&join_granted_ability_list(&ability_text));
    }
    let adds_artifact_type = card_types.contains(&CardType::Artifact);
    let target_is_guaranteed_artifact = effect
        .target_spec
        .as_ref()
        .is_some_and(choose_spec_guarantees_artifact);
    let artifact_type_is_redundant = target_is_guaranteed_artifact && adds_artifact_type;
    let land_addition_surface = preserves_land_types
        && adds_named_types
        && !dynamic_equal_pt_uses_mana_value
        && effect.target_spec.as_ref().is_some_and(|spec| {
            choose_spec_prefers_land_addition_surface(spec, dynamic_equal_pt, plural_target)
        });
    let render_as_addition_to_other_types = !replaces_other_types
        && !explicitly_still_a_land
        && explicitly_still_card_type.is_none()
        && !returned_artifact_creature_animation
        && (explicitly_in_addition
            || returned_permanent_animation
            || (!preserves_land_types && !ability_text.is_empty() && !has_quoted_generic_ability)
            || land_addition_surface);
    if render_as_addition_to_other_types && (explicitly_in_addition || !artifact_type_is_redundant)
    {
        if plural_target {
            text.push_str(if preserves_other_colors {
                " in addition to their other colors and types"
            } else {
                " in addition to their other types"
            });
        } else {
            text.push_str(if preserves_other_colors {
                " in addition to its other colors and types"
            } else {
                " in addition to its other types"
            });
        }
    }
    // "Target creature becomes a Treasure artifact ... and loses all other
    // card types and abilities" (Vraska, Betrayal's Sting): a creature whose
    // card types are replaced by a noncreature set says so explicitly.
    let replaces_creature_type = replaces_other_types
        && !card_types.contains(&CardType::Creature)
        && effect.target_spec.as_ref().is_some_and(|spec| {
            matches!(
                spec.base(),
                ChooseSpec::Object(filter) if filter.card_types.as_slice() == [CardType::Creature]
            )
        });
    if removes_other_abilities {
        // A quoted ability that the sentence continues past carries no
        // closing period ("with \"{T}, Sacrifice this artifact: Add one mana
        // of any color\" and lose all other abilities", Kitesail Larcenist).
        if text.ends_with(".\"") {
            text.truncate(text.len() - 2);
            text.push('"');
        }
        text.push_str(match (plural_target, replaces_creature_type) {
            (true, true) => " and lose all other card types and abilities",
            (false, true) => " and loses all other card types and abilities",
            (true, false) => " and lose all other abilities",
            (false, false) => " and loses all other abilities",
        });
    }
    // The type-retention sentence reads on past a trailing duration.
    let retention_follows = explicitly_still_card_type.is_some()
        || (preserves_land_types && !render_as_addition_to_other_types);
    let leads_with_duration = matches!(
        effect.animation_duration_surface,
        Some(ironsmith_core::AnimationDurationSurface::Leading)
    );
    let tail = apply_continuous_clause_tail(effect, retention_follows && !leads_with_duration);
    let leading_duration = leads_with_duration.then(|| describe_until(&effect.until));
    text = if leading_duration
        .as_ref()
        .is_some_and(|duration| tail.as_deref() == Some(duration.as_str()))
    {
        format!(
            "{}, {}",
            capitalize_first(leading_duration.as_deref().unwrap_or_default()),
            lowercase_first(&text)
        )
    } else {
        // Animation duration placement is carried explicitly. In the absence
        // of the authored-leading marker, keep the duration after the quoted
        // granted ability. Passing `false` here suppresses the generic grant
        // renderer's leading-duration fallback; the helper still moves the
        // quote's final sentence period outside before appending the duration.
        // A composer that took the trailing duration apart from the clause
        // puts it back after the clause, so a quoted granted ability closes
        // as it does before a duration.
        if tail.is_none()
            && !matches!(effect.until, Until::Forever)
            && clause_tail_is_withheld(effect, ClauseTail::Duration)
            && !leads_with_duration
            && !(has_conditioned_quoted_ability && effect.until == Until::EndOfTurn)
        {
            close_quoted_grant_before_tail(&mut text);
        }
        apply_continuous_text_with_tail(text, tail, has_conditioned_quoted_ability)
    };
    if let Some(where_clause) = pt_where_clause {
        if retention_follows {
            // The type-retention sentence reads on past the definition.
            text.push_str(", where X is ");
            text.push_str(&where_clause);
        } else {
            text.push_str(&continuous_where_x_tail(effect, &where_clause));
        }
    }
    if let Some(card_type) = explicitly_still_card_type {
        let word = describe_card_type_word_local(card_type);
        match (still_card_type_sentence, plural_target) {
            (true, true) => {
                text.push_str(". They're still ");
                text.push_str(card_type.plural_name());
            }
            (true, false) => {
                text.push_str(". It's still ");
                text.push_str(&with_indefinite_article(word));
            }
            (false, true) => {
                text.push_str(" that are still ");
                text.push_str(card_type.plural_name());
            }
            (false, false) => {
                text.push_str(" that's still ");
                text.push_str(&with_indefinite_article(word));
            }
        }
    }
    // "Each of those lands is an 8/8 green Elemental creature for as long as
    // it has an awakening counter on it. They're still lands." (Liege of the
    // Tangle): a distributive animation over a tagged land set.
    let mut distributive_land_set = false;
    if explicitly_still_a_land
        && !returned_permanent_animation
        && effect.set_quantifier_surface == Some(ironsmith_core::SetQuantifierSurface::Each)
    {
        for (from, to) in [
            ("Each of them becomes ", "Each of those lands is "),
            ("each of them becomes ", "each of those lands is "),
        ] {
            if let Some(rest) = text.strip_prefix(from) {
                text = format!("{to}{rest}");
                distributive_land_set = true;
                break;
            }
        }
    }
    if preserves_land_types && !render_as_addition_to_other_types {
        if plural_target || distributive_land_set {
            text.push_str(". They're still lands");
        } else if let Some(ironsmith_core::TypeRetentionSurface::StillASubtypedLand(subtype)) =
            effect.type_retention_surface
        {
            let subtype = subtype.to_string();
            text.push_str(&format!(". It's still {} land", with_indefinite_article(&subtype)));
        } else {
            text.push_str(". It's still a land");
        }
    }
    Some(if subject_withheld.get() { text } else { capitalize_first(&text) })
}

fn is_source_controlled_and_tapped_duration(until: &Until) -> bool {
    use ironsmith_core::{
        ContinuousDurationObject as ObjectRef, ContinuousDurationPlayer as PlayerRef,
        ContinuousDurationPredicate as Predicate,
    };

    let Until::ForAsLongAs(Predicate::All(predicates)) = until else {
        return false;
    };
    predicates.len() == 2
        && predicates.iter().any(|predicate| {
            matches!(
                predicate,
                Predicate::ObjectControlledBy {
                    object: ObjectRef::Source,
                    player: PlayerRef::EffectController,
                }
            )
        })
        && predicates
            .iter()
            .any(|predicate| matches!(predicate, Predicate::ObjectTapped(ObjectRef::Source)))
}

fn describe_triggered_creature_entry_replacement_grant(
    effect: &crate::effects::ApplyContinuousEffect,
) -> Option<String> {
    if effect.condition.is_some()
        || !effect.additional_modifications.is_empty()
        || !effect.runtime_modifications.is_empty()
        || !matches!(effect.until, Until::Forever)
        || !effect
            .target_spec
            .as_ref()
            .is_some_and(|spec| choose_spec_references_tag(spec, "triggering"))
    {
        return None;
    }
    let Some(crate::continuous::Modification::AddAbility(ability)) = &effect.modification else {
        return None;
    };
    let model = ability.compiled_model()?;
    let ironsmith_core::StaticAbilityPayload::EntersWithCountersAndSubtypesForFilter {
        filter, ..
    } = &model.payload
    else {
        return None;
    };
    let is_that_creature_filter = filter.card_types.as_slice() == [CardType::Creature]
        && filter.tagged_constraints.iter().any(|constraint| {
            constraint.tag.as_str() == "__it__"
                && matches!(
                    constraint.relation,
                    crate::filter::TaggedOpbjectRelation::IsTaggedObject
                )
        });
    if !is_that_creature_filter {
        return None;
    }

    let display = ability.display();
    let (_, tail) = display.split_once(" enters with ")?;
    Some(format!("That creature enters with {tail}"))
}

/// "that creature's power and toughness" when both values copy the same
/// object's characteristics; otherwise the ordinary "P/T" pair.
pub(crate) fn describe_base_power_toughness_pair(power: &Value, toughness: &Value) -> String {
    match base_power_toughness_pair_reading(power, toughness) {
        BasePowerToughnessPair::SharedOwner(text) | BasePowerToughnessPair::Literal(text) => text,
    }
}

/// How a base power/toughness pair reads: one object's "power and
/// toughness" (a value, introduced by "equal to"), or a literal "P/T".
pub(crate) enum BasePowerToughnessPair {
    SharedOwner(String),
    Literal(String),
}

pub(crate) fn base_power_toughness_pair_reading(
    power: &Value,
    toughness: &Value,
) -> BasePowerToughnessPair {
    if let Some(owner) = shared_power_toughness_owner(power.unhinted(), toughness.unhinted()) {
        return BasePowerToughnessPair::SharedOwner(format!("{owner} power and toughness"));
    }
    BasePowerToughnessPair::Literal(format!(
        "{}/{}",
        describe_value(power),
        describe_value(toughness)
    ))
}

/// A one-turn grant of a blocking allowance reads without "each combat":
/// "can block an additional creature this turn" (Act of Heroism), "can block
/// up to two additional creatures this turn" (Yare), "can block any number
/// of creatures this turn". The count comes from the granted ability.
pub(crate) fn one_turn_additional_block_rule(ability: &crate::static_abilities::StaticAbility) -> String {
    if ability.id() == crate::static_abilities::StaticAbilityId::CanBlockAdditionalCreatureEachCombat {
        return match ability.additional_blockable_attackers() {
            Some(1) | None => "can block an additional creature".to_string(),
            Some(additional) => format!(
                "can block up to {} additional creatures",
                i32::try_from(additional)
                    .ok()
                    .and_then(number_word)
                    .unwrap_or_else(|| additional.to_string())
            ),
        };
    }
    "can block any number of creatures".to_string()
}

/// "this creature's base power and toughness become equal to that
/// creature's power and toughness until end of turn" (Shape Stealer, Eldrazi
/// Mimic): a temporary base P/T set to another object's current pair. The
/// clause is lowercase so an optional instruction can read it causatively
/// ("you may have this creature's base power and toughness become ...").
pub(crate) fn describe_base_pt_becomes_other_pair(
    effect: &crate::effects::ApplyContinuousEffect,
) -> Option<String> {
    if matches!(effect.target, crate::continuous::EffectTarget::Source)
        && effect.additional_modifications.is_empty()
        && effect.runtime_modifications.is_empty()
        && effect.condition.is_none()
        && !effect.grant_only_if_absent
        && effect.until != Until::Forever
        && let Some(crate::continuous::Modification::SetPowerToughness {
            power,
            toughness,
            sublayer: crate::continuous::PtSublayer::Setting,
        }) = effect.modification.as_ref()
        && let (Value::PowerOf(power_spec), Value::ToughnessOf(toughness_spec)) =
            (power.unhinted(), toughness.unhinted())
        && power_spec == toughness_spec
        && !matches!(power_spec.base(), ChooseSpec::Source)
    {
        let (target, plural) = describe_apply_continuous_target(effect);
        if !plural && !target.trim().is_empty() {
            return Some(format!(
                "{}'s base power and toughness become equal to {}{}",
                lowercase_first(target.trim()),
                describe_base_power_toughness_pair(power, toughness),
                continuous_duration_tail(effect)
            ));
        }
    }
    None
}

pub(crate) fn describe_apply_continuous_effect(
    effect: &crate::effects::ApplyContinuousEffect,
) -> Option<String> {
    if let Some(text) = describe_borrowed_keyword_variant_grant(effect) {
        return Some(text);
    }
    // "Until your next turn, this creature's base power becomes twice that
    // card's power and its base toughness becomes twice that card's
    // toughness" (Amplifire): the source's base stats set to a doubled copy
    // of the card a consult just revealed.
    if matches!(effect.target, crate::continuous::EffectTarget::Source)
        && effect.additional_modifications.is_empty()
        && effect.runtime_modifications.is_empty()
        && effect.condition.is_none()
        && !effect.grant_only_if_absent
        && let Some(crate::continuous::Modification::SetPowerToughness {
            power,
            toughness,
            sublayer,
        }) = effect.modification.as_ref()
        && *sublayer == crate::continuous::PtSublayer::Setting
        && let (Value::Scaled(power_inner, 2), Value::Scaled(toughness_inner, 2)) =
            (power.unhinted(), toughness.unhinted())
        && let (Value::PowerOf(power_spec), Value::ToughnessOf(toughness_spec)) =
            (power_inner.unhinted(), toughness_inner.unhinted())
        && power_spec.unhinted() == toughness_spec.unhinted()
        && let ChooseSpec::Tagged(tag) = power_spec.base()
        && tag.kind().is_consult_match()
    {
        let body = "this creature's base power becomes twice that card's power and its base toughness becomes twice that card's toughness";
        return Some(match effect.until {
            Until::Forever => capitalize_first(body),
            ref until => continuous_leading_duration(
                effect,
                ClauseTail::Duration,
                &describe_until(until),
                body,
            ),
        });
    }
    if let Some(reading) = describe_base_pt_becomes_other_pair(effect) {
        return Some(capitalize_first(&reading));
    }
    // "This creature's power becomes the total power of those creatures and
    // its toughness becomes their total toughness." (Dracoplasm): a
    // characteristic-setting P/T pair summed over one shared object set. The
    // SetBasePowerToughnessEffect form renders the same way.
    if effect.additional_modifications.is_empty()
        && effect.runtime_modifications.is_empty()
        && effect.condition.is_none()
        && effect.until == Until::Forever
        && !effect.grant_only_if_absent
        && let Some(crate::continuous::Modification::SetPowerToughness {
            power,
            toughness,
            sublayer: crate::continuous::PtSublayer::Setting,
        }) = effect.modification.as_ref()
        && let (Value::TotalPower(power_set), Value::TotalToughness(toughness_set)) =
            (power.unhinted(), toughness.unhinted())
        && power_set == toughness_set
    {
        let (target, plural) = describe_apply_continuous_target(effect);
        if !plural && !target.trim().is_empty() {
            return Some(format!(
                "{}'s power becomes {} and its toughness becomes their total toughness",
                capitalize_first(target.trim()),
                describe_value(power)
            ));
        }
    }
    // "If it doesn't have \"...,\" it gains that ability" (Musician): render
    // the plain grant, then restate its quoted ability as the presence gate.
    if effect.grant_only_if_absent {
        let mut plain = effect.clone();
        plain.grant_only_if_absent = false;
        let text = describe_apply_continuous_effect(&plain)?;
        let (subject, verb, quoted) = [" gains \"", " gain \""]
            .iter()
            .find_map(|verb| {
                text.split_once(verb)
                    .map(|(subject, quoted)| (subject, verb.trim_end_matches('"'), quoted))
            })?;
        let quoted = quoted.strip_suffix('"')?;
        let quoted = quoted.trim_end_matches('.');
        let subject = lowercase_first(subject.trim());
        let negation = if verb.trim() == "gains" { "doesn't" } else { "don't" };
        return Some(format!(
            "If {subject} {negation} have \"{quoted},\" {subject}{verb}that ability"
        ));
    }
    // A structurally recognized encore activation can use its own mana cost
    // as the granted price. The keyword phrase alone hides that price relation
    // when the grant's duration belongs to the outer instruction.
    if effect.condition.is_none()
        && effect.additional_modifications.is_empty()
        && effect.runtime_modifications.is_empty()
        && effect.until == Until::EndOfTurn
        && let Some(crate::continuous::Modification::AddAbilityGeneric(ability)) = &effect.modification
        && let Some(keyword) = describe_keyword_ability(ability).and_then(|text| {
            text.strip_suffix(" its mana cost")
                .filter(|keyword| matches!(*keyword, "Encore" | "Embalm" | "Eternalize"))
                .map(str::to_ascii_lowercase)
        })
    {
        // "gains embalm until end of turn. The embalm cost is equal to its
        // mana cost" (Cursecloth Wrappings).
        let (target, _) = describe_apply_continuous_target(effect);
        return Some(format!(
            "{}gains {keyword}{}. The {keyword} cost is equal to its mana cost",
            continuous_subject_lead(effect, &target),
            continuous_inline_duration(effect, "until end of turn")
        ));
    }
    if effect.condition.is_none()
        && effect.additional_modifications.is_empty()
        && effect.runtime_modifications.is_empty()
        && effect.until == Until::EndOfTurn
        && let Some(crate::continuous::Modification::AddAbility(ability)) = &effect.modification
        && matches!(
            ability.id(),
            crate::static_abilities::StaticAbilityId::CanBlockAnyNumber
                | crate::static_abilities::StaticAbilityId::CanBlockAdditionalCreatureEachCombat
        )
    {
        let (target, _) = describe_apply_continuous_target(effect);
        return Some(format!(
            "{}{}{}",
            continuous_subject_lead(effect, &target),
            one_turn_additional_block_rule(ability),
            continuous_inline_duration(effect, "this turn")
        ));
    }
    if effect.condition.is_none()
        && effect.additional_modifications.is_empty()
        && effect.runtime_modifications.is_empty()
        && effect.until == Until::EndOfTurn
        && let Some(crate::continuous::Modification::AddAbility(ability)) = &effect.modification
        && ability.id() == crate::static_abilities::StaticAbilityId::CanAttackAsThoughNoDefender
    {
        let (target, plural) = describe_apply_continuous_target(effect);
        let (target, plural) = if let crate::continuous::EffectTarget::Filter(filter) =
            &effect.target
            && effect.target_spec.as_ref().is_none_or(|spec| {
                !spec.is_target()
                    && matches!(spec.base(), ChooseSpec::Object(_) | ChooseSpec::All(_))
            }) {
            let mut filter = filter.clone();
            filter.set_set_quantifier_surface(None);
            (
                capitalize_first(&pluralize_noun_phrase(strip_leading_article(
                    &filter.description(),
                ))),
                true,
            )
        } else {
            (target, plural)
        };
        return Some(format!(
            "{}can attack{} as though {} didn't have defender",
            continuous_subject_lead(effect, &target),
            if crate::compiled_text::turn_duration_is_shared() {
                String::new()
            } else {
                continuous_inline_duration(effect, "this turn")
            },
            if plural { "they" } else { "it" }
        ));
    }
    // "X target blocked creatures assign their combat damage this turn as
    // though they weren't blocked" (Outmaneuver) / "You may have creatures
    // you control assign their combat damage this turn as though they weren't
    // blocked" (Predatory Focus): a one-turn combat-damage rule, not a quoted
    // ability.
    if effect.condition.is_none()
        && effect.additional_modifications.is_empty()
        && effect.runtime_modifications.is_empty()
        && effect.until == Until::EndOfTurn
        && let Some(crate::continuous::Modification::AddAbility(ability)) = &effect.modification
        && matches!(
            ability.id(),
            crate::static_abilities::StaticAbilityId::AssignsDamageAsUnblocked
                | crate::static_abilities::StaticAbilityId::MayAssignDamageAsUnblocked
        )
    {
        let (target, plural) = describe_apply_continuous_target(effect);
        let (verb, possessive, pronoun, be) = if plural {
            ("assign", "their", "they", "weren't")
        } else {
            ("assigns", "its", "it", "weren't")
        };
        if ability.id() == crate::static_abilities::StaticAbilityId::MayAssignDamageAsUnblocked {
            return Some(format!(
                "You may have {} assign {possessive} combat damage{} as though {pronoun} {be} blocked",
                lowercase_first(&target),
                continuous_inline_duration(effect, "this turn")
            ));
        }
        return Some(format!(
            "{}{verb} {possessive} combat damage{} as though {pronoun} {be} blocked",
            continuous_subject_lead(effect, &capitalize_first(&target)),
            continuous_inline_duration(effect, "this turn")
        ));
    }
    if effect.condition.is_none()
        && effect.target_spec.is_none()
        && effect.additional_modifications.is_empty()
        && effect.runtime_modifications.is_empty()
        && matches!(effect.until, Until::EndOfTurn)
        && let crate::continuous::EffectTarget::Filter(filter) = &effect.target
        && filter.has_as_you_cast_this_turn_surface()
        && filter.stack_kind == Some(crate::filter::StackObjectKind::Spell)
        && filter.cast_by == Some(PlayerFilter::You)
        && filter.zone == Some(Zone::Hand)
        && let Some(crate::continuous::Modification::AddAbility(ability)) = &effect.modification
        && ability.is_keyword()
    {
        let mut rendered = format!(
            "As you cast spells from your hand this turn, they gain {}",
            lowercase_first(&ability.display())
        );
        if ability.id() == crate::static_abilities::StaticAbilityId::Cascade {
            rendered.push(' ');
            rendered.push_str(STANDARD_REMINDER_OPEN_SENTINEL);
            rendered.push_str("When you cast the spell, exile cards from the top of your library until you exile a nonland card that costs less. You may cast it without paying its mana cost. Put the exiled cards on the bottom in a random order.");
            rendered.push_str(STANDARD_REMINDER_CLOSE_SENTINEL);
        }
        return Some(rendered);
    }
    let (mut target, plural_target) = describe_apply_continuous_target(effect);
    if let Some(surface) = source_generic_ability_grant_target_surface(effect) {
        target = surface;
    }
    if let Some(text) = describe_entry_counter_ability_grant(effect, &target) {
        return Some(text);
    }
    if let Some(text) = describe_triggered_creature_entry_replacement_grant(effect) {
        return Some(text);
    }
    if effect.condition.is_none()
        && effect.additional_modifications.is_empty()
        && effect.runtime_modifications.is_empty()
        && matches!(effect.target, crate::continuous::EffectTarget::Source)
        && effect
            .target_spec
            .as_ref()
            .is_some_and(|spec| matches!(spec.base(), ChooseSpec::Source))
        && matches!(effect.until, Until::EndOfTurn)
        && let Some(crate::continuous::Modification::AddAbility(ability)) = &effect.modification
        && let Some(model) = ability.compiled_model()
        && let ironsmith_core::StaticAbilityPayload::TargetingAsThoughNoAbility(spec) =
            &model.payload
    {
        // An audit reads the typed spec, never its authored sentence.
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            let rule = crate::compiled_text::audit_readings::targeting_as_though_no_ability(spec);
            return Some(continuous_leading_duration(
                effect,
                ClauseTail::Duration,
                "until end of turn",
                &lowercase_first(&rule),
            ));
        }
        let display = spec
            .display
            .strip_prefix("this can ")
            .map(|tail| format!("{} can {tail}", lowercase_first(&target)))
            .unwrap_or_else(|| spec.display.clone());
        return Some(continuous_leading_duration(
            effect,
            ClauseTail::Duration,
            "until end of turn",
            &lowercase_first(&display),
        ));
    }
    if effect.condition.is_none()
        && effect.additional_modifications.is_empty()
        && effect.runtime_modifications.is_empty()
        && matches!(effect.until, Until::EndOfTurn)
        && let Some(crate::continuous::Modification::AddAbility(ability)) = &effect.modification
        && let Some(additional) = ability.additional_blockable_attackers()
        && additional > 0
    {
        let blocker_count = if additional == 1 {
            "an additional creature".to_string()
        } else {
            format!("{additional} additional creatures")
        };
        return Some(format!(
            "{}can block {blocker_count}{}",
            continuous_subject_lead(effect, &target),
            continuous_inline_duration(effect, "this turn")
        ));
    }
    // A whole-line rules static that got modeled as a self-grant would read
    // "It gains players can't search libraries" — the static carries its own
    // subject, so print it verbatim with the duration tail.
    if effect.additional_modifications.is_empty()
        && effect.runtime_modifications.is_empty()
        && effect.condition.is_none()
        && let Some(crate::continuous::Modification::AddAbility(ability)) = &effect.modification
        && ability.granted_inline_ability().is_none()
        && !ability.is_keyword()
    {
        let display = ability.display();
        let lower = display.to_ascii_lowercase();
        let global_subject = [
            "players can't ",
            "players cant ",
            "each player ",
            "each creature ",
            "noncreature spells ",
            "creature spells ",
            "spells ",
            "activated abilities ",
        ]
        .iter()
        .any(|prefix| lower.starts_with(prefix));
        if global_subject {
            let text = capitalize_first(&display);
            return Some(apply_continuous_text_with_tail(
                text,
                apply_continuous_clause_tail(effect, false),
                false,
            ));
        }
    }
    if let Some(text) = describe_dies_return_counter_grant(effect, &target) {
        return Some(text);
    }
    if let Some(text) = describe_attack_block_if_able_apply_continuous(effect, &target) {
        return Some(text);
    }
    if let Some(text) = describe_turn_long_per_blocker_tax(effect) {
        return Some(text);
    }
    if let Some(text) = describe_apply_continuous_animation_effect(effect, &target, plural_target) {
        return Some(text);
    }
    if matches!(effect.target, crate::continuous::EffectTarget::Source)
        && effect.additional_modifications.is_empty()
        && effect.runtime_modifications.is_empty()
        && matches!(effect.until, Until::Forever)
        && let Some(crate::continuous::Modification::AddAbility(ability)) = &effect.modification
        && ability.id() == crate::static_abilities::StaticAbilityId::CanAttackAsThoughHaste
        && let Some(Condition::Not(inner)) = &effect.condition
        && matches!(
            inner.as_ref(),
            Condition::ObjectEnteredBattlefieldThisTurn(filter) if *filter == ObjectFilter::source()
        )
    {
        return Some(
            "This creature can attack as though it had haste unless it entered this turn"
                .to_string(),
        );
    }
    if effect.modification.is_none()
        && effect.additional_modifications.is_empty()
        && matches!(
            effect.runtime_modifications.as_slice(),
            [crate::effects::continuous::RuntimeModification::ChangeControllerToEffectController]
        )
    {
        if let Some(text) = describe_gain_control_target_player_creatures(effect) {
            return Some(text);
        }
        let mut text = format!("Gain control of {target}");
        if (effect.condition == Some(Condition::SourceIsTapped)
            && matches!(effect.until, Until::SourceUntaps))
            || is_source_controlled_and_tapped_duration(&effect.until)
        {
            let source = apply_continuous_source_reference_text(effect);
            text.push_str(&continuous_inline_duration(
                effect,
                &format!("for as long as you control {source} and {source} remains tapped"),
            ));
        } else if !matches!(effect.until, Until::Forever) {
            text.push_str(&clause_tail(
                effect,
                ClauseTail::Duration,
                format!(" {}", describe_until(&effect.until)),
            ));
        }
        return Some(text);
    }
    if effect.modification.is_none()
        && effect.additional_modifications.is_empty()
        && let [crate::effects::continuous::RuntimeModification::ChangeControllerToPlayer(player)] =
            effect.runtime_modifications.as_slice()
    {
        let controller_text = match player {
            PlayerFilter::MostLifeTied => "the player with the most life".to_string(),
            PlayerFilter::LowestLifeTied => "the player with the lowest life total".to_string(),
            _ => describe_player_filter(player),
        };
        // "they gain control" (Emberwilde Djinn): a plural pronoun subject
        // takes the plain verb.
        let verb = if matches!(controller_text.as_str(), "they" | "you") {
            "gain"
        } else {
            "gains"
        };
        // A composer may ask for this clause in parts ("another player of
        // your choice may gain control of that permanent").
        let lead = split_clause_verb(
            effect,
            || (ClauseActor::Player(player.clone()), controller_text.clone()),
            "gain",
            "gains",
        )
        .unwrap_or_else(|| format!("{} {verb}", capitalize_first(&controller_text)));
        let mut text = format!("{lead} control of {target}");
        if !matches!(effect.until, Until::Forever) {
            text.push_str(&clause_tail(
                effect,
                ClauseTail::Duration,
                format!(" {}", describe_until(&effect.until)),
            ));
        }
        return Some(text);
    }
    if effect.additional_modifications.is_empty()
        && matches!(
            effect.runtime_modifications.as_slice(),
            [crate::effects::continuous::RuntimeModification::ChangeControllerToEffectController]
        )
        && let Some(crate::continuous::Modification::AddAbility(ability)) = &effect.modification
        && ability.id() == crate::static_abilities::StaticAbilityId::Haste
    {
        let mut text = format!("Gain control of {target}");
        if !matches!(effect.until, Until::Forever) {
            text.push_str(&continuous_inline_duration(effect, &describe_until(&effect.until)));
        }
        text.push_str(". ");
        text.push_str(&capitalize_first(&target));
        text.push_str(" gains haste");
        text.push_str(&continuous_duration_tail(effect));
        return Some(text);
    }
    if effect.modification.is_none()
        && effect.additional_modifications.is_empty()
        && let [
            crate::effects::continuous::RuntimeModification::ModifyPowerToughness {
                power,
                toughness,
            },
        ] = effect.runtime_modifications.as_slice()
        && let Some(text) = describe_dynamic_runtime_pt_clause(
            target.as_str(),
            // A composer may take the subject, the duration and the where-X
            // definition apart from the clause.
            &RuntimePtClauseParts {
                subject: &|| continuous_subject_lead(effect, &target),
                duration: &|duration| clause_tail(effect, ClauseTail::Duration, duration),
                where_x: &|where_x| clause_tail(effect, ClauseTail::WhereX, where_x),
                inline_duration: &|duration| {
                    clause_tail(effect, ClauseTail::InlineDuration, duration)
                },
            },
            plural_target,
            effect.target_spec.as_ref(),
            power,
            toughness,
            &effect.until,
        )
    {
        return Some(text);
    }
    if let Some(text) =
        describe_doesnt_untap_apply_continuous_effect(effect, &target, plural_target)
    {
        return Some(text);
    }
    if matches!(
        effect.modification.as_ref(),
        Some(crate::continuous::Modification::SwitchPowerToughness)
    ) && effect.additional_modifications.is_empty()
        && effect.runtime_modifications.is_empty()
    {
        if let Some(spec) = effect.target_spec.as_ref()
            && let ChooseSpec::WithCount(inner, count) = spec.unhinted()
            && matches!(inner.unhinted(), ChooseSpec::Target(_))
            && count.min == 0
            && !count.dynamic_x
            && !count.up_to_x
            && !count.random
            && !count.explicit_exactly
            && count.max.is_none_or(|maximum| maximum > 1)
        {
            let mut text = format!(
                "Switch the power and toughness of each of {}",
                lowercase_first(&describe_choose_spec(spec))
            );
            if !matches!(effect.until, Until::Forever) {
                text.push_str(&clause_tail(
                    effect,
                    ClauseTail::Duration,
                    format!(" {}", describe_until(&effect.until)),
                ));
            }
            return Some(text);
        }
        let mut text = format!(
            "Switch {} power and toughness",
            possessive_runtime_pt_target(&target)
        );
        if !matches!(effect.until, Until::Forever) {
            text.push_str(&clause_tail(
                effect,
                ClauseTail::Duration,
                format!(" {}", describe_until(&effect.until)),
            ));
        }
        return Some(text);
    }

    let mut clauses = describe_apply_continuous_clauses(effect, plural_target);
    if clauses.is_empty() {
        return None;
    }
    // Granting suspend lowers as its two constituent triggered abilities;
    // oracle just says "gains suspend".
    if clauses
        .iter()
        .all(|clause| clause.starts_with("gains \"Suspend — "))
    {
        clauses = vec!["gains suspend".to_string()];
    }

    // "each gain haste until end of turn and can't be blocked this turn
    // except by creatures with haste" (Agility Bobblehead): the one-turn
    // evasion rule reads inline after the keyword grant rather than as a
    // quoted granted ability.
    if effect.until == Until::EndOfTurn && effect.condition.is_none() {
        let joined = join_with_and(&clauses);
        if let Some((keyword_grant, evasion)) =
            joined
                .split_once(" and \"Can't be blocked except by ")
                .or_else(|| joined.split_once(" and \"This source can't be blocked except by "))
            && let Some(blockers) = evasion.strip_suffix(".\"")
            && !keyword_grant.contains('"')
            && !blockers.contains('"')
        {
            let mut text = format!(
                "{}{keyword_grant}{} and can't be blocked this turn except by {blockers}",
                continuous_subject_lead(effect, &target),
                continuous_inline_duration(effect, "until end of turn")
            );
            if let Some(spec) = effect.target_spec.as_ref()
                && let Some(where_clause) = choose_spec_dynamic_count_value_where_clause(spec)
            {
                text.push_str(&clause_tail(effect, ClauseTail::WhereX, where_clause));
            }
            return Some(text);
        }
    }
    let quoted_granted_ability = clauses.iter().any(|clause| clause.contains('"'));
    // The clause opens with its subject unless its condition leads ("If
    // ..., <subject> gets ..."); a composer may take an opening subject
    // apart from the clause.
    let condition_leads = effect.condition.is_some()
        && !matches!(effect.until, Until::ThisLeavesTheBattlefield)
        && !(effect.condition == Some(Condition::SourceIsTapped)
            && matches!(effect.until, Until::SourceUntaps));
    let subject = if condition_leads {
        format!("{target} ")
    } else {
        continuous_subject_lead(effect, &target)
    };
    let mut text = format!("{subject}{}", join_with_and(&clauses));
    let tail = apply_continuous_clause_tail(effect, false);
    // A composer that took the trailing duration apart from the clause puts
    // it back after the clause, so a quoted granted ability closes as it
    // does before a duration. (A quoted grant until end of turn states that
    // duration in front, and closes as the end of the sentence.)
    if tail.is_none()
        && !matches!(effect.until, Until::Forever)
        && clause_tail_is_withheld(effect, ClauseTail::Duration)
        && effect.animation_duration_surface
            != Some(ironsmith_core::AnimationDurationSurface::Leading)
        && !(quoted_granted_ability && effect.until == Until::EndOfTurn)
    {
        close_quoted_grant_before_tail(&mut text);
    }
    // A permanent effect's tail holds only its copy exceptions.
    if tail.is_some()
        && matches!(effect.until, Until::Forever)
        && effect.runtime_modifications.iter().any(|runtime| {
            matches!(
                runtime,
                crate::effects::continuous::RuntimeModification::CopyOf { source, preserve_source_abilities, .. } | crate::effects::continuous::RuntimeModification::CopyOfWithAbilities { source, preserve_source_abilities, .. }
                    if source_linked_exiled_creature_copy_surface(effect, source).is_some()
                        || (*preserve_source_abilities && matches!(source.base(), ChooseSpec::Tagged(_)))
            )
        })
    {
        text.push(',');
    }
    let leading_duration = matches!(
        effect.animation_duration_surface,
        Some(ironsmith_core::AnimationDurationSurface::Leading)
    )
    .then(|| describe_until(&effect.until));
    text = if let Some(duration) = leading_duration
        .filter(|duration| tail.as_deref() == Some(duration.as_str()))
    {
        // "Until your next turn, up to one target creature gains reach and
        // vigilance" (Vivien, Champion of the Wilds).
        format!("{}, {}", capitalize_first(&duration), lowercase_first(&text))
    } else {
        apply_continuous_text_with_tail(text, tail, quoted_granted_ability)
    };
    if let Some(where_x) = effect.runtime_modifications.iter().find_map(|runtime| {
            let crate::effects::continuous::RuntimeModification::ModifyPowerToughness {
                power,
                toughness,
            } = runtime
            else {
                return None;
            };
            if matches!(power.unhinted(), Value::Fixed(_))
                && let Some(inner) = negated_where_x_inner(toughness)
            {
                return describe_where_x_basis(inner);
            }
            (power.unhinted() == toughness.unhinted()
                && power.has_surface_hint(ValueSurfaceHint::WhereXIs))
            .then(|| describe_where_x_basis(power))
            .flatten()
        })
    {
        text.push_str(&clause_tail(effect, ClauseTail::WhereX, format!(", where X is {where_x}")));
    }
    if let Some(where_x) = effect
            .modification
            .iter()
            .chain(effect.additional_modifications.iter())
            .find_map(|modification| {
                let crate::continuous::Modification::SetPowerToughness {
                    power, toughness, ..
                } = modification
                else {
                    return None;
                };
                (power.unhinted() == toughness.unhinted()
                    && power.has_surface_hint(ValueSurfaceHint::WhereXIs))
                .then(|| describe_where_x_basis(power).unwrap_or_else(|| describe_value(power)))
            })
    {
        text.push_str(&clause_tail(effect, ClauseTail::WhereX, format!(", where X is {where_x}")));
    }
    if let Some(spec) = effect.target_spec.as_ref()
        && let Some(where_clause) = choose_spec_dynamic_count_value_where_clause(spec)
    {
        text.push_str(&clause_tail(effect, ClauseTail::WhereX, where_clause));
    }
    let text = if matches!(
        effect.set_quantifier_surface,
        Some(
            ironsmith_core::SetQuantifierSurface::Each
                | ironsmith_core::SetQuantifierSurface::They
                | ironsmith_core::SetQuantifierSurface::Those
        )
    ) {
        text
    } else {
        normalize_each_other_continuous_subject(text)
    };
    if let Some(condition) = &effect.condition
        && !matches!(effect.until, Until::ThisLeavesTheBattlefield)
        && !(effect.condition == Some(Condition::SourceIsTapped)
            && matches!(effect.until, Until::SourceUntaps))
    {
        return Some(format!(
            "If {}, {}",
            describe_condition(condition),
            lowercase_first(&text)
        ));
    }
    Some(text)
}

/// Render an executable entry-counter static as the entry event it models.
///
/// The runtime represents a resolving sentence such as `This creature enters
/// with X counters ...` by granting the entering object a typed replacement
/// ability.  Treating that representation as an ordinary ability grant leaks
/// both the implementation verb (`gains`) and compact `Value` debug output.
/// Keep this recognizer deliberately narrow: one permanent grant, no
/// condition, no sibling/runtime modifications, and the typed entry-counter
/// payload.  Source grants use `This permanent` so the enclosing ability
/// renderer can substitute its actual source kind.
fn describe_entry_counter_ability_grant(
    effect: &crate::effects::ApplyContinuousEffect,
    target: &str,
) -> Option<String> {
    if effect.condition.is_some()
        || !effect.additional_modifications.is_empty()
        || !effect.runtime_modifications.is_empty()
        || !matches!(effect.until, Until::Forever)
    {
        return None;
    }
    let crate::continuous::Modification::AddAbility(ability) = effect.modification.as_ref()? else {
        return None;
    };
    let ironsmith_core::StaticAbilityPayload::EntersWithCountersValue { counter, count } =
        &ability.compiled_model()?.payload
    else {
        return None;
    };
    let counter_phrase = describe_as_enters_counter_phrase_on_it(count, *counter);
    let targets_source = effect
        .target_spec
        .as_ref()
        .map(|spec| matches!(spec.unhinted(), ChooseSpec::Source))
        .unwrap_or_else(|| matches!(effect.target, crate::continuous::EffectTarget::Source));
    let subject = if targets_source {
        "This permanent"
    } else {
        target
    };
    Some(format!(
        "{}enters with {counter_phrase}",
        continuous_subject_lead(effect, subject)
    ))
}

#[cfg(test)]
mod optional_multi_target_switch_tests {
    const LINE: &str =
        "Switch the power and toughness of each of up to two target creatures until end of turn.";
    const UNBOUNDED_LINE: &str = "Switch the power and toughness of each of any number of target creatures until end of turn.";

    #[test]
    fn trailing_optional_target_surface_survives_the_public_route() {
        let definition = crate::CardDefinitionBuilder::new(crate::ids::CardId::new(), "Invert")
            .card_types(vec![crate::types::CardType::Instant])
            .parse_text(LINE)
            .expect("trailing optional switch target should parse");
        assert_eq!(
            crate::compiled_text::compiled_text_lines(&definition),
            [LINE]
        );

        let definition =
            crate::CardDefinitionBuilder::new(crate::ids::CardId::new(), "Unbounded Switch Probe")
                .card_types(vec![crate::types::CardType::Creature])
                .parse_text(UNBOUNDED_LINE)
                .expect("unbounded optional switch targets should parse");
        assert_eq!(
            crate::compiled_text::compiled_text_lines(&definition),
            [UNBOUNDED_LINE]
        );

        let singular = "Switch target creature's power and toughness until end of turn.";
        let definition =
            crate::CardDefinitionBuilder::new(crate::ids::CardId::new(), "Singular Switch Probe")
                .card_types(vec![crate::types::CardType::Instant])
                .parse_text(singular)
                .expect("ordinary leading switch target should still parse");
        assert_eq!(
            crate::compiled_text::compiled_text_lines(&definition),
            [singular]
        );
    }
}

/// Render the structural shape produced by a turn-long global cost to block.
///
/// Each affected creature receives one source-relative `BlockCost`, so the
/// payment is made once for each creature declared as a blocker. Keep this
/// structural: the display label is deliberately not consulted.
fn describe_turn_long_per_blocker_tax(
    effect: &crate::effects::ApplyContinuousEffect,
) -> Option<String> {
    if !matches!(effect.until, Until::EndOfTurn)
        || effect.target_spec.is_some()
        || !effect.additional_modifications.is_empty()
        || !effect.runtime_modifications.is_empty()
        || effect.condition.is_some()
        || effect.target != crate::continuous::EffectTarget::Filter(ObjectFilter::creature())
    {
        return None;
    }
    let crate::continuous::Modification::AddAbility(ability) = effect.modification.as_ref()? else {
        return None;
    };
    let block_cost = ability.block_cost_model()?;
    if block_cost.is_attached_to_source()
        || block_cost.blockers() != &ObjectFilter::source()
        || block_cost.attackers() != &ObjectFilter::creature()
    {
        return None;
    }
    let dynamic = block_cost.cost().dynamic_mana_cost()?;
    if !dynamic.base.has_x()
        || dynamic.x_value.is_some()
        || dynamic.additional_generic.is_some()
        || dynamic.multiplier.is_some()
    {
        return None;
    }
    let cost = describe_total_cost(block_cost.cost());
    Some(continuous_leading_duration(
        effect,
        ClauseTail::InlineDuration,
        "this turn",
        &format!(
            "creatures can't block unless their controller pays {cost} for each blocking creature they control"
        ),
    ))
}

pub(crate) fn apply_continuous_text_with_tail(
    mut text: String,
    tail: Option<String>,
    quoted_granted_ability: bool,
) -> String {
    let Some(tail) = tail else {
        return text;
    };
    if tail == "until end of turn" && quoted_granted_ability {
        return format!("Until end of turn, {}", lowercase_first(&text));
    }
    // The clause builder closes a quoted granted ability with the sentence-final
    // period inside the quote. That is only oracle's shape when the sentence ends
    // there; once a duration follows ("gains \"{T}: Draw a card\" for as long as
    // ..."), the period has to come back out, otherwise the text reads as two
    // sentences and clause-level comparison splits it at the stray period.
    close_quoted_grant_before_tail(&mut text);
    text.push(' ');
    text.push_str(&tail);
    text
}

/// Close a quoted granted ability that a tail follows: its sentence-final
/// period comes back out of the quote.
fn close_quoted_grant_before_tail(text: &mut String) {
    if text.ends_with(".\"") {
        text.truncate(text.len() - 2);
        text.push('"');
    }
}

pub(crate) fn normalize_each_other_continuous_subject(text: String) -> String {
    let (prefix, rest) = if let Some(rest) = text.strip_prefix("each other ") {
        ("other", rest)
    } else {
        return text;
    };

    for (singular_verb, plural_verb) in [
        (" gets ", " get "),
        (" gains ", " gain "),
        (" has ", " have "),
        (" loses ", " lose "),
    ] {
        if let Some((subject, tail)) = rest.split_once(singular_verb) {
            return format!(
                "{prefix} {}{plural_verb}{tail}",
                pluralize_noun_phrase(subject)
            );
        }
    }

    text
}

pub(crate) fn describe_dies_return_counter_grant(
    effect: &crate::effects::ApplyContinuousEffect,
    target: &str,
) -> Option<String> {
    if effect.until != Until::EndOfTurn
        || effect.condition.is_some()
        || !effect.additional_modifications.is_empty()
        || !effect.runtime_modifications.is_empty()
    {
        return None;
    }
    let crate::continuous::Modification::AddAbilityGeneric(ability) =
        effect.modification.as_ref()?
    else {
        return None;
    };
    let AbilityKind::Triggered(triggered) = &ability.kind else {
        return None;
    };
    if triggered.trigger.display() != "When this creature dies" {
        return None;
    }
    let effects = triggered.effects.flattened_default_effects();
    let has_return = effects.iter().any(|effect| {
        let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() else {
            return false;
        };
        let inner = tagged
            .effect
            .downcast_ref::<crate::effects::TaggedEffect>()
            .map(|nested| nested.effect.as_ref())
            .unwrap_or(tagged.effect.as_ref());
        let Some(move_to_zone) = inner.downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move) else {
            return false;
        };
        move_to_zone.zone == Zone::Battlefield
            && move_to_zone.enters_tapped
            && matches!(
                move_to_zone.battlefield_controller,
                crate::effects::BattlefieldController::Owner
            )
    });
    if !has_return {
        return None;
    }
    let has_counter = effects.iter().any(|effect| {
        effect
            .downcast_ref::<crate::effects::PutCountersEffect>()
            .is_some_and(|put| {
                put.counter_type == CounterType::PlusOnePlusOne
                    && put.amount == Value::Fixed(1)
                    && matches!(put.target, ChooseSpec::Tagged(_))
            })
    });
    if !has_counter {
        return None;
    }
    Some(format!(
        "{}gains \"When this creature dies, return it to the battlefield tapped under its owner's control with a +1/+1 counter on it\"{}",
        continuous_subject_lead(effect, target),
        continuous_duration_tail(effect)
    ))
}

pub(crate) fn describe_attack_block_if_able_apply_continuous(
    effect: &crate::effects::ApplyContinuousEffect,
    target: &str,
) -> Option<String> {
    let scope = match effect.until {
        Until::EndOfTurn => "this turn",
        Until::EndOfCombat => "this combat",
        _ => return None,
    };
    if effect.condition.is_some() || !effect.runtime_modifications.is_empty() {
        return None;
    }

    let mut has_must_attack = false;
    let mut has_must_block = false;
    let mut saw_ability = false;
    let mut visit_modification = |modification: &crate::continuous::Modification| match modification
    {
        crate::continuous::Modification::AddAbility(ability) => {
            saw_ability = true;
            match ability.id() {
                crate::static_abilities::StaticAbilityId::MustAttack => has_must_attack = true,
                crate::static_abilities::StaticAbilityId::MustBlock => has_must_block = true,
                _ => return false,
            }
            true
        }
        _ => false,
    };

    if let Some(modification) = &effect.modification
        && !visit_modification(modification)
    {
        return None;
    }
    for modification in &effect.additional_modifications {
        if !visit_modification(modification) {
            return None;
        }
    }
    if !saw_ability {
        return None;
    }

    let plural = crate::compiled_text::merge_passes::subject_is_plural(target)
        || target.split_whitespace().next().is_some_and(|first| {
            let first = first.to_ascii_lowercase();
            first.ends_with('s') && !matches!(first.as_str(), "this" | "its" | "his")
        });
    let (attack, block) = if plural {
        ("attack", "block")
    } else {
        ("attacks", "blocks")
    };
    let requirement = match (has_must_attack, has_must_block) {
        (true, true) => format!("{attack} or {block}"),
        (true, false) => attack.to_string(),
        (false, true) => block.to_string(),
        (false, false) => return None,
    };
    Some(format!(
        "{}{requirement}{} if able",
        continuous_subject_lead(effect, target),
        continuous_inline_duration(effect, scope)
    ))
}

pub(crate) fn describe_color_subtype_addition_pair(
    first: &crate::effects::ApplyContinuousEffect,
    second: &crate::effects::ApplyContinuousEffect,
    target: &str,
    plural_target: bool,
) -> Option<String> {
    if !first.additional_modifications.is_empty()
        || !second.additional_modifications.is_empty()
        || !first.runtime_modifications.is_empty()
        || !second.runtime_modifications.is_empty()
    {
        return None;
    }

    let (colors, subtypes) = match (&first.modification, &second.modification) {
        (
            Some(crate::continuous::Modification::AddColors(colors)),
            Some(crate::continuous::Modification::AddSubtypes(subtypes)),
        ) => (*colors, subtypes),
        (
            Some(crate::continuous::Modification::AddSubtypes(subtypes)),
            Some(crate::continuous::Modification::AddColors(colors)),
        ) => (*colors, subtypes),
        _ => return None,
    };
    if colors.is_empty() || subtypes.is_empty() {
        return None;
    }

    let subtype_words = subtypes
        .iter()
        .map(|subtype| subtype.to_string().to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    let descriptor = format!(
        "{} {subtype_words}",
        describe_token_color_words(colors, false)
    );
    let descriptor = if plural_target {
        pluralize_noun_phrase(&descriptor)
    } else {
        with_indefinite_article(&descriptor)
    };
    let verb = if plural_target { "become" } else { "becomes" };
    let other = if plural_target {
        "their other colors and types"
    } else {
        "its other colors and types"
    };
    let mut text = format!("{target} {verb} {descriptor} in addition to {other}");
    if let Some(tail) = describe_apply_continuous_tail(first) {
        text.push(' ');
        text.push_str(&tail);
    }
    Some(normalize_each_other_continuous_subject(text))
}

pub(crate) fn describe_compact_apply_continuous_pair(
    first: &crate::effects::ApplyContinuousEffect,
    second: &crate::effects::ApplyContinuousEffect,
) -> Option<String> {
    if first.target != second.target
        || first.target_spec != second.target_spec
        || first.until != second.until
        || first.condition != second.condition
        || apply_continuous_preserves_source_abilities(first)
            != apply_continuous_preserves_source_abilities(second)
    {
        return None;
    }

    let (target, plural_target) = describe_apply_continuous_target(first);
    if let Some(text) = describe_color_subtype_addition_pair(first, second, &target, plural_target)
    {
        return Some(text);
    }
    let mut clauses = describe_apply_continuous_clauses(first, plural_target);
    clauses.extend(describe_apply_continuous_clauses(second, plural_target));
    if clauses.is_empty() {
        return None;
    }

    let quoted_granted_ability = clauses.iter().any(|clause| clause.contains('"'));
    let text = apply_continuous_text_with_tail(
        format!("{target} {}", join_with_and(&clauses)),
        describe_apply_continuous_tail(first),
        quoted_granted_ability,
    );
    Some(normalize_each_other_continuous_subject(text))
}

pub(crate) fn describe_compact_tagged_apply_continuous_pair(
    first_effect: &Effect,
    second_effect: &Effect,
) -> Option<String> {
    let tagged = first_effect.downcast_ref::<crate::effects::TaggedEffect>()?;
    if !is_implicit_reference_tag(tagged.tag.as_str()) {
        return None;
    }

    let first = tagged
        .effect
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    let second = if let Some(apply) =
        second_effect.downcast_ref::<crate::effects::ApplyContinuousEffect>()
    {
        apply
    } else if let Some(tagged) = second_effect.downcast_ref::<crate::effects::TaggedEffect>()
        && is_implicit_reference_tag(tagged.tag.as_str())
    {
        tagged
            .effect
            .downcast_ref::<crate::effects::ApplyContinuousEffect>()?
    } else {
        return None;
    };

    let first_spec = first.target_spec.as_ref()?;
    let second_spec = second.target_spec.as_ref()?;
    if !choose_spec_references_tag(second_spec, tagged.tag.as_str()) {
        return None;
    }
    if choose_spec_references_tag(first_spec, tagged.tag.as_str()) {
        return None;
    }
    if first.target != second.target
        || apply_continuous_preserves_source_abilities(first)
            != apply_continuous_preserves_source_abilities(second)
    {
        return None;
    }

    let (target, plural_target) = describe_apply_continuous_target(first);
    if let Some(text) = describe_color_subtype_addition_pair(first, second, &target, plural_target)
    {
        return Some(text);
    }
    if tagged_apply_pair_preserves_animated_land(first, second)
        && (first.until == second.until || matches!(second.until, Until::Forever))
        && (first.condition == second.condition || second.condition.is_none())
        && let Some(text) =
            describe_apply_continuous_animation_effect(first, &target, plural_target)
    {
        return Some(text);
    }
    if first.until != second.until || first.condition != second.condition {
        return None;
    }

    let mut clauses = describe_apply_continuous_clauses(first, plural_target);
    clauses.extend(describe_apply_continuous_clauses(second, plural_target));
    if clauses.is_empty() {
        return None;
    }

    let quoted_granted_ability = clauses.iter().any(|clause| clause.contains('"'));
    let text = apply_continuous_text_with_tail(
        format!("{target} {}", join_with_and(&clauses)),
        describe_apply_continuous_tail(first),
        quoted_granted_ability,
    );
    Some(normalize_each_other_continuous_subject(text))
}

pub(crate) fn tagged_apply_pair_preserves_animated_land(
    first: &crate::effects::ApplyContinuousEffect,
    second: &crate::effects::ApplyContinuousEffect,
) -> bool {
    matches!(
        &first.modification,
        Some(crate::continuous::Modification::AddCardTypes(card_types))
            if card_types.contains(&CardType::Creature)
    ) && matches!(
        &second.modification,
        Some(crate::continuous::Modification::AddCardTypes(card_types))
            if card_types.len() == 1 && card_types.contains(&CardType::Land)
    ) && second.additional_modifications.is_empty()
        && second.runtime_modifications.is_empty()
        && first
            .target_spec
            .as_ref()
            .and_then(choose_spec_land_filter)
            .is_some()
}

pub(crate) fn choose_spec_references_tag(spec: &ChooseSpec, tag: &str) -> bool {
    match spec {
        ChooseSpec::Tagged(candidate) => candidate.as_str() == tag,
        ChooseSpec::Target(inner) | ChooseSpec::WithCount(inner, _) => {
            choose_spec_references_tag(inner, tag)
        }
        _ => false,
    }
}

pub(crate) fn describe_attached_object_for_tag(tag: &str, spec: Option<&ChooseSpec>) -> String {
    let enchanted = ironsmith_core::filter_model::enchanted_object_reference("permanent");
    let default = match tag {
        "enchanted" => enchanted.as_str(),
        "equipped" => "equipped creature",
        _ => "attached object",
    };

    if tag != "enchanted" {
        return default.to_string();
    }

    let spec = match spec {
        Some(ChooseSpec::Target(inner) | ChooseSpec::WithCount(inner, _)) => Some(inner.as_ref()),
        other => other,
    };

    let Some(ChooseSpec::Object(filter) | ChooseSpec::All(filter)) = spec else {
        return default.to_string();
    };
    let references_tag = filter.tagged_constraints.iter().any(|constraint| {
        constraint.tag.as_str() == tag
            && matches!(
                constraint.relation,
                crate::filter::TaggedOpbjectRelation::IsTaggedObject
            )
    });
    if !references_tag {
        return default.to_string();
    }

    if filter.subtypes.contains(&Subtype::Equipment) {
        return format!("{tag} Equipment");
    }

    if filter.card_types.len() == 1 && filter.all_card_types.is_empty() {
        return format!(
            "enchanted {}",
            describe_card_type_word_local(filter.card_types[0])
        );
    }

    default.to_string()
}

pub(crate) fn describe_tag_attached_then_tap_or_untap(
    tag_attached: &crate::effects::TagAttachedToSourceEffect,
    next: &Effect,
) -> Option<String> {
    let tag = tag_attached.tag.as_str();
    if !matches!(tag, "enchanted" | "equipped" | "fortified") {
        return None;
    }

    if let Some(tap) = next.downcast_ref::<crate::effects::TapEffect>()
        && choose_spec_references_tag(&tap.target, tag)
    {
        let attached_object = describe_attached_object_for_tag(tag, Some(&tap.target));
        return Some(format!("Tap {attached_object}"));
    }
    if let Some(untap) = next.downcast_ref::<crate::effects::UntapEffect>()
        && choose_spec_references_tag(&untap.target, tag)
    {
        let attached_object = describe_attached_object_for_tag(tag, Some(&untap.target));
        return Some(format!("Untap {attached_object}"));
    }
    None
}

pub(crate) fn describe_tag_attached_then_unattach(
    tag_attached: &crate::effects::TagAttachedToSourceEffect,
    next: &Effect,
) -> Option<String> {
    let tag = tag_attached.tag.as_str();
    if !matches!(tag, "enchanted" | "equipped" | "fortified") {
        return None;
    }
    let unattach = next.downcast_ref::<crate::effects::UnattachObjectsEffect>()?;
    if !choose_spec_filter_references_tag(&unattach.objects, tag)
        && !choose_spec_references_tag(&unattach.objects, tag)
    {
        return None;
    }
    Some(format!(
        "Unattach {}",
        describe_attached_object_for_tag(tag, Some(&unattach.objects))
    ))
}

pub(crate) fn describe_gain_control_target_player_creatures(
    effect: &crate::effects::ApplyContinuousEffect,
) -> Option<String> {
    if !matches!(effect.until, Until::Forever) {
        return None;
    }
    let crate::continuous::EffectTarget::Filter(filter) = &effect.target else {
        return None;
    };
    if filter.zone != Some(Zone::Battlefield)
        || filter.card_types != [CardType::Creature]
        || filter.controller.is_none()
    {
        return None;
    }
    let Some(PlayerFilter::Target(player)) = &filter.controller else {
        return None;
    };
    let player = describe_player_filter(&PlayerFilter::Target(player.clone()));
    Some(format!("Gain control of all creatures {player} controls"))
}

pub(crate) fn object_filter_references_tag(filter: &ObjectFilter, tag: &str) -> bool {
    filter.tagged_constraints.iter().any(|constraint| {
        constraint.tag.as_str() == tag
            && matches!(
                constraint.relation,
                crate::filter::TaggedOpbjectRelation::IsTaggedObject
            )
    }) || filter
        .any_of
        .iter()
        .any(|candidate| object_filter_references_tag(candidate, tag))
}

pub(crate) fn choose_spec_filter_references_tag(spec: &ChooseSpec, tag: &str) -> bool {
    match spec {
        ChooseSpec::Object(filter) | ChooseSpec::All(filter) => {
            object_filter_references_tag(filter, tag)
        }
        ChooseSpec::Target(inner) | ChooseSpec::WithCount(inner, _) => {
            choose_spec_filter_references_tag(inner, tag)
        }
        _ => false,
    }
}

pub(crate) fn describe_tag_attached_then_double_power(
    tag_attached: &crate::effects::TagAttachedToSourceEffect,
    next: &Effect,
) -> Option<String> {
    let tag = tag_attached.tag.as_str();
    if tag != "equipped" {
        return None;
    }
    let apply = next.downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    if apply.until != Until::EndOfTurn
        || apply.condition.is_some()
        || apply.modification.is_some()
        || !apply.additional_modifications.is_empty()
        || apply.runtime_modifications.len() != 1
        || !apply
            .target_spec
            .as_ref()
            .is_some_and(|spec| choose_spec_filter_references_tag(spec, tag))
    {
        return None;
    }
    let crate::effects::RuntimeModification::ModifyPowerToughness { power, toughness } =
        &apply.runtime_modifications[0]
    else {
        return None;
    };
    if *toughness != Value::Fixed(0) {
        return None;
    }
    let Value::PowerOf(power_spec) = power else {
        return None;
    };
    if !choose_spec_filter_references_tag(power_spec, tag) {
        return None;
    }
    let attached_object = describe_attached_object_for_tag(tag, apply.target_spec.as_ref());
    Some(format!(
        "Double {attached_object}'s power until end of turn"
    ))
}

pub(crate) fn is_generated_internal_tag(tag: &str) -> bool {
    effect_text_shared::is_generated_internal_tag(tag)
}

pub(crate) fn is_implicit_reference_tag(tag: &str) -> bool {
    effect_text_shared::is_implicit_reference_tag(tag)
}

pub(crate) fn is_aura_only_filter(filter: &ObjectFilter) -> bool {
    if filter.subtypes.as_slice() != [Subtype::Aura] {
        return false;
    }
    if !filter.card_types.is_empty() && filter.card_types.as_slice() != [CardType::Enchantment] {
        return false;
    }
    let mut bare = filter.clone();
    bare.subtypes.clear();
    if bare.card_types.as_slice() == [CardType::Enchantment] {
        bare.card_types.clear();
    }
    bare == ObjectFilter::default()
}

pub(crate) fn describe_attached_object_color_condition(
    tag: &TagKey,
    filter: &ObjectFilter,
) -> Option<String> {
    let enchanted = ironsmith_core::filter_model::enchanted_object_reference("creature");
    let subject = match tag.as_str() {
        "enchanted" => enchanted.as_str(),
        "equipped" => "equipped creature",
        _ => return None,
    };
    let colors = filter.colors?;
    let mut bare = filter.clone();
    bare.colors = None;
    // Battlefield-zone scaffolding doesn't change the adjective predicate
    // ("enchanted creature is white", not "is a white permanent").
    if matches!(bare.zone, Some(Zone::Battlefield)) {
        bare.zone = None;
    }
    if bare != ObjectFilter::default() {
        return None;
    }
    let color_text = describe_token_color_words(colors, false);
    if color_text.is_empty() {
        return None;
    }
    Some(format!("{subject} is {color_text}"))
}

pub(crate) fn describe_attached_object_type_condition(
    tag: &TagKey,
    filter: &ObjectFilter,
) -> Option<String> {
    let enchanted = ironsmith_core::filter_model::enchanted_object_reference("creature");
    let subject = match tag.as_str() {
        "enchanted" => enchanted.as_str(),
        "equipped" => "equipped creature",
        _ => return None,
    };

    if filter.subtypes.len() == 1 {
        let subtype = format!("{:?}", filter.subtypes[0]).to_ascii_lowercase();
        let mut bare = filter.clone();
        bare.subtypes.clear();
        if bare == ObjectFilter::default() {
            return Some(format!(
                "{subject} is {}",
                with_indefinite_article(&subtype)
            ));
        }
    }

    if filter.card_types.len() == 1 {
        let card_type = filter.card_types[0].to_string().to_ascii_lowercase();
        let mut bare = filter.clone();
        bare.card_types.clear();
        if bare == ObjectFilter::default() {
            return Some(format!(
                "{subject} is {}",
                with_indefinite_article(&card_type)
            ));
        }
    }

    // Subtype list on the attached object ("enchanted creature is a Wolf or
    // Werewolf" — Howl of the Hunt).
    if !filter.subtypes.is_empty() && filter.card_types.len() <= 1 {
        let mut bare = filter.clone();
        bare.subtypes.clear();
        bare.card_types.clear();
        bare.type_or_subtype_union = false;
        bare.zone = None;
        if bare == ObjectFilter::default() {
            let names = filter
                .subtypes
                .iter()
                .map(|subtype| format!("{subtype:?}"))
                .collect::<Vec<_>>()
                .join(" or ");
            return Some(format!("{subject} is {}", with_indefinite_article(&names)));
        }
    }

    // Tap state on the attached object ("enchanted creature is untapped" —
    // Narcolepsy).
    if filter.tapped != filter.untapped && filter.card_types.len() <= 1 {
        let mut bare = filter.clone();
        bare.tapped = false;
        bare.untapped = false;
        bare.card_types.clear();
        bare.zone = None;
        if bare == ObjectFilter::default() {
            let state = if filter.untapped {
                "untapped"
            } else {
                "tapped"
            };
            return Some(format!("{subject} is {state}"));
        }
    }

    // Combat state on the attached object ("as long as enchanted creature is
    // attacking alone" — Security Bypass).
    if filter.attacking && filter.card_types.len() <= 1 {
        let mut bare = filter.clone();
        bare.attacking = false;
        bare.attacking_alone = false;
        bare.card_types.clear();
        bare.zone = None;
        if bare == ObjectFilter::default() {
            let state = if filter.attacking_alone {
                "attacking alone"
            } else {
                "attacking"
            };
            return Some(format!("{subject} is {state}"));
        }
    }

    // Supertype or ability predicate on the attached creature ("as long as
    // equipped creature is legendary" — Champion's Helm; "as long as
    // equipped creature has defender" — Warmonger's Chariot).
    let mut bare = filter.clone();
    if bare.card_types.as_slice() == [CardType::Creature] {
        bare.card_types.clear();
    }
    if matches!(bare.zone, Some(Zone::Battlefield)) {
        bare.zone = None;
    }
    if !bare.supertypes.is_empty() {
        let mut rest = bare.clone();
        rest.supertypes.clear();
        if rest == ObjectFilter::default() {
            let words = bare
                .supertypes
                .iter()
                .map(|supertype| supertype.to_string().to_ascii_lowercase())
                .collect::<Vec<_>>()
                .join(" ");
            return Some(format!("{subject} is {words}"));
        }
    }
    None
}

pub(crate) fn describe_until(until: &Until) -> String {
    match until {
        Until::Forever => "forever".to_string(),
        Until::Perpetual => "perpetually".to_string(),
        Until::EndOfTurn => "until end of turn".to_string(),
        Until::EndOfTurnOrAnyPlayerRolls { result, .. } => format!(
            "until end of turn, or until any player rolls a {result}, whichever comes first"
        ),
        Until::YourNextTurn => "until your next turn".to_string(),
        Until::OpponentsNextTurn => "until an opponent's next turn".to_string(),
        Until::YourNextTurnEnd => "until the end of your next turn".to_string(),
        Until::YourNextUpkeep => "until your next upkeep".to_string(),
        Until::YourNextUpkeepEnd => "until the end of your next upkeep".to_string(),
        Until::NextEndStep => "until the next end step".to_string(),
        Until::YourNextEndStep => "until the beginning of your next end step".to_string(),
        Until::ControllersNextUntapStep => "during its controller's next untap step".to_string(),
        Until::YourNextUntapStep => "during your next untap step".to_string(),
        Until::UntilControllersNextUntapStep { .. } => "until its controller's next untap step".to_string(),
        Until::PlayersNextUntapStep { .. } => "during that player's next untap step".to_string(),
        Until::PlayersNextTurn { .. } => "until that player's next turn".to_string(),
        Until::PlayersNextTurnEnd { player } => format!(
            "until the end of {} next turn",
            crate::triggers::describe_player_filter_possessive(player)
        ),
        Until::EndOfCombat => "until end of combat".to_string(),
        Until::EndOfCombatOnYourNextTurn => "until end of combat on your next turn".to_string(),
        Until::APlayerPlaneswalks { .. } => "until a player planeswalks".to_string(),
        Until::AnyPlayerCastsCreatureSpell { .. } => {
            "until a player casts a creature spell".to_string()
        }
        // The authored "for as long as this ... remains on the battlefield"
        // lowers to `ForAsLongAs(ObjectOnBattlefield(Source))`; this variant
        // is the "until this ... leaves the battlefield" surface.
        Until::ThisLeavesTheBattlefield => "until this source leaves the battlefield".to_string(),
        Until::SourceUntaps => format!("for as long as {} remains tapped", crate::compiled_text::source_bound_reference("this source")),
        Until::YouStopControllingThis => format!("for as long as you control {}", crate::compiled_text::source_bound_reference("this source")),
        Until::ForAsLongAs(predicate) => describe_continuous_duration_predicate(predicate),
        Until::TurnsPass(turns) => format!("for {} turn(s)", describe_value(turns)),
        Until::ObjectIsCast { object, from_zone } => format!(
            "until {} is cast from {}",
            match object {
                ironsmith_core::ContinuousDurationObject::Tagged(tag)
                    if tag.as_str() == ironsmith_core::tag::SOURCE_EXILED_SELF_TAG =>
                    std::borrow::Cow::Borrowed("this card"),
                _ => describe_duration_object(object),
            },
            match from_zone {
                Zone::Exile => "exile",
                Zone::Hand => "hand",
                Zone::Graveyard => "the graveyard",
                Zone::Library => "the library",
                Zone::Command => "the command zone",
                Zone::Battlefield => "the battlefield",
                Zone::Stack => "the stack",
                Zone::Ante => "ante",
                Zone::OutsideGame => "outside the game",
            }
        ),
    }
}

fn describe_duration_object(
    reference: &ironsmith_core::ContinuousDurationObject,
) -> std::borrow::Cow<'static, str> {
    use std::borrow::Cow;
    match reference {
        ironsmith_core::ContinuousDurationObject::Source => {
            Cow::Borrowed(ironsmith_core::filter_model::this_src())
        }
        ironsmith_core::ContinuousDurationObject::SourceInZone(_) => Cow::Borrowed("this card"),
        ironsmith_core::ContinuousDurationObject::AffectedObject => Cow::Borrowed("it"),
        ironsmith_core::ContinuousDurationObject::Tagged(tag) => {
            ironsmith_core::filter_model::tagged_object_noun(tag.as_str())
                .map_or(Cow::Borrowed("that object"), |noun| Cow::Owned(format!("that {noun}")))
        }
        ironsmith_core::ContinuousDurationObject::Specific(_) => Cow::Borrowed("that object"),
    }
}

/// The duration object as the subject of a source-bound phrase ("remains
/// on the battlefield", "you control ..."): the source names the trigger's
/// bound subject when one is in scope.
fn describe_duration_bound_object(reference: &ironsmith_core::ContinuousDurationObject) -> String {
    match reference {
        ironsmith_core::ContinuousDurationObject::Source => crate::compiled_text::source_bound_this_src(),
        other => describe_duration_object(other).to_string(),
    }
}

fn describe_duration_object_possessive(
    reference: &ironsmith_core::ContinuousDurationObject,
) -> String {
    match reference {
        ironsmith_core::ContinuousDurationObject::AffectedObject => "its".to_string(),
        other => format!("{}'s", describe_duration_object(other)),
    }
}

fn describe_continuous_duration_predicate(
    predicate: &ironsmith_core::ContinuousDurationPredicate,
) -> String {
    use ironsmith_core::ContinuousDurationPredicate as Predicate;

    let clause = match predicate {
        Predicate::All(predicates) => predicates
            .iter()
            .map(|predicate| {
                describe_continuous_duration_predicate(predicate)
                    .strip_prefix("for as long as ")
                    .unwrap_or_default()
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join(" and "),
        Predicate::ObjectOnBattlefield(object) => {
            format!(
                "{} remains on the battlefield",
                describe_duration_bound_object(object)
            )
        }
        Predicate::ObjectInZone { object, zone } => {
            format!("{} remains in {}", describe_duration_bound_object(object), zone)
        }
        Predicate::ObjectTapped(object) => {
            format!("{} remains tapped", describe_duration_bound_object(object))
        }
        Predicate::ObjectControlledBy { object, player } => match player {
            // A tagged duration object is the whole set the instruction named
            // ("both of them", "those creatures"); the engine holds the
            // effect while every one of them stays under your control.
            ironsmith_core::ContinuousDurationPlayer::EffectController
                if matches!(object, ironsmith_core::ContinuousDurationObject::Tagged(_)) =>
            {
                "you control them".to_string()
            }
            ironsmith_core::ContinuousDurationPlayer::EffectController => {
                format!("you control {}", describe_duration_bound_object(object))
            }
            ironsmith_core::ContinuousDurationPlayer::ControllerOf(controller_object) => format!(
                "{} controller controls {}",
                describe_duration_object_possessive(controller_object),
                describe_duration_object(object)
            ),
            ironsmith_core::ContinuousDurationPlayer::Tagged(_)
            | ironsmith_core::ContinuousDurationPlayer::Specific(_) => {
                format!("that player controls {}", describe_duration_object(object))
            }
        },
        Predicate::ObjectHasCounter {
            object,
            counter_type,
            minimum,
        } => {
            let counter = if *minimum == 1 {
                with_indefinite_article(&format!("{} counter", counter_type.description()))
            } else {
                format!("{minimum} {} counters", counter_type.description())
            };
            format!("{} has {counter} on it", describe_duration_object(object))
        }
        // "for as long as this Equipment remains attached to it" (Assimilation
        // Aegis): the source's own attachment persists; another tagged
        // attachment "is attached" (Eriette).
        Predicate::ObjectAttachedTo {
            attachment,
            attached_to,
        } => format!(
            "{} {} attached to {}",
            if matches!(attachment, ironsmith_core::ContinuousDurationObject::Source) {
                describe_duration_bound_object(attachment)
            } else {
                describe_duration_object(attachment).to_string()
            },
            if matches!(attachment, ironsmith_core::ContinuousDurationObject::Source) {
                "remains"
            } else {
                "is"
            },
            describe_duration_object(attached_to)
        ),
        Predicate::ObjectIsEnchanted(object) => {
            format!("{} is enchanted", describe_duration_object(object))
        }
        Predicate::ObjectFaceUp(object) => {
            format!("{} is face up", describe_duration_object(object))
        }
        Predicate::PlayerIsMonarch(player) => match player {
            ironsmith_core::ContinuousDurationPlayer::EffectController => {
                "you're the monarch".to_string()
            }
            // The player is latched when the effect begins (the affected
            // object's controller then), so it reads as that player even
            // after the object changes control (Garland, Royal Kidnapper).
            ironsmith_core::ContinuousDurationPlayer::ControllerOf(
                ironsmith_core::ContinuousDurationObject::AffectedObject,
            ) => "they're the monarch".to_string(),
            ironsmith_core::ContinuousDurationPlayer::ControllerOf(object) => format!(
                "{} controller is the monarch",
                describe_duration_object_possessive(object)
            ),
            ironsmith_core::ContinuousDurationPlayer::Tagged(_)
            | ironsmith_core::ContinuousDurationPlayer::Specific(_) => {
                "that player is the monarch".to_string()
            }
        },
        Predicate::ObjectPowerAtMostObject { lesser, greater } => format!(
            "{}'s power remains less than or equal to {}'s power",
            describe_duration_object(lesser),
            describe_duration_object(greater)
        ),
    };
    format!("for as long as {clause}")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UntapRestrictionSubject {
    text: String,
    plural: bool,
    controller_is_you: bool,
    /// "They don't untap during their controller's next untap step": the
    /// plural pronoun keeps the per-object possessive, matching the
    /// tap-freeze bundle's back-reference.
    pronoun_controller_step: bool,
    /// Set when the subject is a per-object "Each ..." reading of a set, so a
    /// one-shot restriction can restate the set in the plural.
    distributive: Option<UntapDistributiveSubject>,
}

/// The set behind a distributive untap-restriction subject.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UntapDistributiveSubject {
    /// "Each of those creatures": the plural noun of a tagged set.
    OfThose(String),
    /// "Each creature target player controls": the filter's description.
    Each(String),
}

impl UntapRestrictionSubject {
    pub(crate) fn singular(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            plural: false,
            controller_is_you: false,
            pronoun_controller_step: false,
            distributive: None,
        }
    }

    pub(crate) fn plural(text: impl Into<String>, controller_is_you: bool) -> Self {
        Self {
            text: text.into(),
            plural: true,
            controller_is_you,
            pronoun_controller_step: false,
            distributive: None,
        }
    }

    pub(crate) fn source(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            plural: false,
            controller_is_you: true,
            pronoun_controller_step: false,
            distributive: None,
        }
    }

    pub(crate) fn controlled_by_you(text: impl Into<String>, plural: bool) -> Self {
        Self {
            text: text.into(),
            plural,
            controller_is_you: true,
            pronoun_controller_step: false,
            distributive: None,
        }
    }
}

pub(crate) fn untap_restriction_filter_noun(filter: &ObjectFilter) -> &'static str {
    match filter.card_types.as_slice() {
        [CardType::Artifact] => "artifact",
        [CardType::Battle] => "battle",
        [CardType::Creature] => "creature",
        [CardType::Enchantment] => "enchantment",
        [CardType::Land] => "land",
        [CardType::Planeswalker] => "planeswalker",
        // A tagged back-reference keeps its authored noun as surface only
        // ("Each of those creatures doesn't untap ...").
        [] if filter.explicit_card_type_noun() == Some(CardType::Creature) => "creature",
        _ => "permanent",
    }
}

fn default_untap_restriction_subject(filter: &ObjectFilter) -> UntapRestrictionSubject {
    if !filter.any_of.is_empty() {
        let subjects = filter
            .any_of
            .iter()
            .map(|branch| {
                let description = branch.description();
                let description = strip_indefinite_article(&description).trim();
                format!("each {description}")
            })
            .collect::<Vec<_>>();
        let text = capitalize_first(&join_with_and(&subjects));
        let controlled_by_you = filter
            .any_of
            .iter()
            .all(|branch| branch.controller == Some(PlayerFilter::You));
        return if controlled_by_you {
            UntapRestrictionSubject::controlled_by_you(text, false)
        } else {
            UntapRestrictionSubject::singular(text)
        };
    }

    if filter.source {
        let subject = filter
            .source_surface
            .as_ref()
            .map(describe_source_reference_surface_text)
            .unwrap_or_else(|| format!("this {}", untap_restriction_filter_noun(filter)));
        return UntapRestrictionSubject::source(capitalize_first(&subject));
    }

    let tagged = filter
        .tagged_constraints
        .iter()
        .filter(|constraint| {
            constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
        })
        .collect::<Vec<_>>();
    if let [constraint] = tagged.as_slice() {
        // "Tap it and up to one target creature. They don't untap during
        // their controllers' next untap steps." (Dragon Turtle): a helper
        // group tag names several separately chosen objects; with no shared
        // type noun it reads as the plural pronoun.
        if constraint.tag.kind().has_role(crate::tag::TagRole::TappedGroup)
            && filter.card_types.is_empty()
            && filter.controller != Some(PlayerFilter::You)
        {
            return UntapRestrictionSubject::plural("They".to_string(), false);
        }
        // "Tap all creatures that blocked this creature this turn. They
        // don't untap ..." (Joven's Ferrets): an authored plural pronoun
        // with no type noun names the whole tapped set.
        if filter.has_plural_pronoun_reference_surface()
            && filter.card_types.is_empty()
            && filter.controller != Some(PlayerFilter::You)
        {
            return UntapRestrictionSubject {
                pronoun_controller_step: true,
                ..UntapRestrictionSubject::plural("They", false)
            };
        }
        let mut distributive = None;
        let text = if matches!(constraint.tag.as_str(), "__it__" | "it") {
            "It".to_string()
        } else if filter.has_plural_object_noun_surface() {
            // A back-reference to a tagged set ("those creatures") keeps each
            // member as the singular subject of its own untap step.
            let nouns = format!("{}s", untap_restriction_filter_noun(filter));
            let text = format!("Each of those {nouns}");
            distributive = Some(UntapDistributiveSubject::OfThose(nouns));
            text
        } else {
            format!("That {}", untap_restriction_filter_noun(filter))
        };
        return if filter.controller == Some(PlayerFilter::You) {
            UntapRestrictionSubject::controlled_by_you(text, false)
        } else {
            UntapRestrictionSubject {
                distributive,
                ..UntapRestrictionSubject::singular(text)
            }
        };
    }

    let description = filter.description();
    let description = strip_indefinite_article(&description).trim();
    if filter.controller == Some(PlayerFilter::You) {
        return UntapRestrictionSubject::plural(
            capitalize_first(&pluralize_relative_object_phrase(description)),
            true,
        );
    }

    UntapRestrictionSubject {
        distributive: Some(UntapDistributiveSubject::Each(description.to_string())),
        ..UntapRestrictionSubject::singular(format!("Each {description}"))
    }
}

pub(crate) fn describe_untap_restriction_for_subject(
    cant: &crate::effects::CantEffect,
    subject: UntapRestrictionSubject,
) -> Option<String> {
    let crate::effect::Restriction::Untap(_) = &cant.restriction else {
        return None;
    };
    if !matches!(
        cant.duration,
        Until::Forever
            | Until::ControllersNextUntapStep
            | Until::YourNextUntapStep
            | Until::PlayersNextUntapStep { .. }
            | Until::ThisLeavesTheBattlefield
            | Until::SourceUntaps
            | Until::YouStopControllingThis
            | Until::ForAsLongAs(_)
    ) {
        return None;
    }

    let verb = if subject.plural {
        "don't untap"
    } else {
        "doesn't untap"
    };
    let controller_step = if subject.controller_is_you {
        "your untap step"
    } else if subject.pronoun_controller_step {
        "their controller's untap step"
    } else if subject.plural {
        "their controllers' untap steps"
    } else {
        "its controller's untap step"
    };
    let controller_next_step = if subject.controller_is_you {
        "your next untap step"
    } else if subject.pronoun_controller_step
        || (subject.plural
            && cant.duration_surface == crate::effect::RestrictionDurationSurface::NextUntapSteps(1))
    {
        "their controller's next untap step"
    } else if subject.plural {
        "their controllers' next untap steps"
    } else {
        "its controller's next untap step"
    };

    let mut text = match cant.duration {
        Until::PlayersNextUntapStep { .. } => format!("{} {verb} during that player's next untap step", subject.text),
        Until::YourNextUntapStep => format!("{} {verb} during your next untap step", subject.text),
        Until::ControllersNextUntapStep
            if matches!(
                cant.duration_surface,
                crate::effect::RestrictionDurationSurface::NextUntapSteps(count) if count > 1
            ) =>
        {
            // "It doesn't untap during its controller's next two untap
            // steps" (Telekinesis): the restriction covers `count` steps.
            let count = cant.duration_surface.additional_untap_steps() + 1;
            let count_text = number_word(count as i32).unwrap_or_else(|| count.to_string());
            let owner = if subject.controller_is_you {
                "your".to_string()
            } else if subject.plural {
                "their controllers'".to_string()
            } else {
                "its controller's".to_string()
            };
            format!("{} {verb} during {owner} next {count_text} untap steps", subject.text)
        }
        Until::ControllersNextUntapStep => {
            format!("{} {verb} during {controller_next_step}", subject.text)
        }
        _ => format!("{} {verb} during {controller_step}", subject.text),
    };
    if matches!(
        cant.duration,
        Until::ThisLeavesTheBattlefield
            | Until::SourceUntaps
            | Until::YouStopControllingThis
            | Until::ForAsLongAs(_)
    ) {
        text.push(' ');
        text.push_str(&describe_until(&cant.duration));
    }
    Some(text)
}

pub(crate) fn describe_untap_restriction_oracle(
    cant: &crate::effects::CantEffect,
) -> Option<String> {
    let crate::effect::Restriction::Untap(filter) = &cant.restriction else {
        return None;
    };
    let mut subject = default_untap_restriction_subject(filter);
    // "Each of those creatures doesn't untap during its controller's next
    // untap step" (Juvenile Mist Dragon): an authored distributive subject
    // keeps the per-object singular.
    if filter.set_quantifier_surface() == Some(ironsmith_core::SetQuantifierSurface::Each) {
        return describe_untap_restriction_for_subject(cant, subject);
    }
    // A one-shot "next untap step" restriction over a set reads in the plural
    // in oracle ("Those creatures don't untap during their controllers' next
    // untap steps", "Creatures target player controls don't untap during that
    // player's next untap step"). Durable restrictions keep the per-object
    // singular ("Each of those creatures doesn't untap ... for as long as ...").
    if !subject.plural && !subject.controller_is_you {
        match &subject.distributive {
            Some(UntapDistributiveSubject::OfThose(nouns))
                if matches!(
                    cant.duration,
                    Until::ControllersNextUntapStep | Until::PlayersNextUntapStep { .. }
                ) =>
            {
                subject = UntapRestrictionSubject::plural(format!("Those {nouns}"), false);
            }
            Some(UntapDistributiveSubject::Each(description))
                if matches!(cant.duration, Until::PlayersNextUntapStep { .. }) =>
            {
                subject = UntapRestrictionSubject::plural(
                    capitalize_first(&pluralize_relative_object_phrase(description)),
                    false,
                );
            }
            _ => {}
        }
    }
    describe_untap_restriction_for_subject(cant, subject)
}

/// The one source restriction of a damage filter, as the description in
/// "from <description> sources"; `None` when the filter restricts its
/// sources in no way or in more than one.
pub(crate) fn damage_filter_sole_source_phrase(
    filter: &crate::prevention::DamageFilter,
) -> Option<String> {
    if filter.from_specific_source.is_some() || filter.excluded_specific_source.is_some() {
        return None;
    }
    let mut phrases = damage_filter_source_phrases(filter);
    (phrases.len() == 1).then(|| phrases.remove(0))
}

/// Each source restriction of a damage filter (by filter, by card type, by
/// color), as the description in "from <description> sources".
fn damage_filter_source_phrases(filter: &crate::prevention::DamageFilter) -> Vec<String> {
    let mut parts = Vec::new();
    if let Some(source_filter) = &filter.from_source {
        let source_text = if source_filter.zone == Some(Zone::Battlefield)
            && source_filter.controller == Some(PlayerFilter::Opponent)
        {
            let mut bare = source_filter.clone();
            bare.controller = None;
            let subject = pluralize_noun_phrase(
                bare.describe().without_article().trim(),
            );
            format!("{subject} your opponents control")
        } else {
            // "from black sources": a closing generic "permanent" head
            // gives way to the "sources" noun the caller supplies.
            let phrase = source_filter.describe();
            match phrase.before_head() {
                Some(adjectives)
                    if !adjectives.is_empty()
                        && phrase.generic_head() == Some(ironsmith_core::filter_model::FilterHeadNoun::Permanent)
                        && phrase.after_head().is_some_and(str::is_empty) =>
                {
                    adjectives.trim_end().to_string()
                }
                _ => phrase.into_text(),
            }
        };
        parts.push(source_text);
    }
    if let Some(source_types) = &filter.from_card_types
        && !source_types.is_empty()
    {
        let text = source_types
            .iter()
            .map(|card_type| card_type.name().to_string())
            .collect::<Vec<_>>()
            .join(" or ");
        parts.push(text);
    }
    if let Some(source_colors) = &filter.from_colors
        && !source_colors.is_empty()
    {
        let text = source_colors
            .iter()
            .map(|color| color.name().to_string())
            .collect::<Vec<_>>()
            .join(" or ");
        parts.push(text);
    }
    parts
}

pub(crate) fn describe_damage_filter(filter: &crate::prevention::DamageFilter) -> String {
    let mut parts = Vec::new();
    if filter.combat_only {
        parts.push("combat damage".to_string());
    } else if filter.noncombat_only {
        parts.push("noncombat damage".to_string());
    } else {
        parts.push("all damage".to_string());
    }
    for source in damage_filter_source_phrases(filter) {
        parts.push(format!("from {source} sources"));
    }
    if filter.from_specific_source.is_some() {
        parts.push("from that source".to_string());
    }
    if filter.excluded_specific_source.is_some() {
        parts.push("other than that source".to_string());
    }

    parts.join(" ")
}

/// The source quality of a prevention rider: "damage from a black source is
/// prevented this way". A bare color names only the source's color.
pub(crate) fn prevention_rider_source_text(filter: &ObjectFilter) -> String {
    if let Some(colors) = filter.colors
        && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
            colors: None,
            ..ironsmith_core::filter_model::ObjectFilterFields::from(filter.clone())
        })) == ObjectFilter::default()
    {
        let mut color_words = Vec::new();
        for (color, word) in [
            (crate::color::Color::White, "white"),
            (crate::color::Color::Blue, "blue"),
            (crate::color::Color::Black, "black"),
            (crate::color::Color::Red, "red"),
            (crate::color::Color::Green, "green"),
        ] {
            if colors.contains(color) {
                color_words.push(word);
            }
        }
        // Every color word starts with a consonant.
        return format!("a {} source", color_words.join(" or "));
    }
    describe_prevention_damage_source(filter, false)
}

pub(crate) fn describe_prevention_damage_source(filter: &ObjectFilter, chosen: bool) -> String {
    let phrase = filter.describe();
    let description = phrase.text();
    let bare = strip_indefinite_article(description).trim();
    if bare.is_empty() {
        return if chosen {
            "a source of your choice".to_string()
        } else {
            "a source".to_string()
        };
    }

    let creature_only = filter.card_types.len() == 1
        && filter.card_types[0] == CardType::Creature
        && filter.all_card_types.is_empty();
    if creature_only {
        if chosen {
            // "a creature of your choice with shadow": the choice marker
            // follows the head noun and its scope, ahead of the qualifiers.
            if let Some(qualifiers) = phrase.qualifiers().filter(|rest| !rest.is_empty())
                && let Some(head) = phrase.through_scope()
            {
                return format!(
                    "{} of your choice{qualifiers}",
                    with_indefinite_article(strip_indefinite_article(head).trim())
                );
            }
            return format!("{} of your choice", with_indefinite_article(bare));
        }
        return with_indefinite_article(bare);
    }

    // An untyped source filter matches sources in every zone (spells on the
    // stack included), so it names its head noun "source" rather than the
    // generic "permanent" fallback ("a black source", not "a black permanent
    // source").
    let source_phrase = filter.describe_with_default_noun("source");
    // The context noun is the head only of an untyped, zone-unrestricted
    // filter.
    let source_headed = source_phrase.generic_head() == Some(ironsmith_core::filter_model::FilterHeadNoun::Context);
    let source_described = source_phrase.text();
    // "a source of your choice that shares a color with the exiled card"
    // (Mourner's Shield): the choice marker follows the head noun, before
    // any relative qualifier.
    if chosen
        && source_described != description
        && source_headed
        && source_phrase.exclusion().is_none()
        && !source_phrase.is_target()
        && let Some(rest) = source_phrase
            .after_leading_head()
            .filter(|rest| !rest.is_empty())
    {
        return format!("a source of your choice{rest}");
    }
    let source = if source_described != description {
        with_indefinite_article(strip_indefinite_article(source_described).trim())
    } else {
        with_indefinite_article(&format!("{bare} source"))
    };
    if chosen {
        // "a source of your choice of the chosen color" (Story Circle): the
        // choice phrase attaches to the head noun, ahead of its qualifiers.
        format!("{source} of your choice")
    } else {
        source
    }
}

fn describe_prevention_matching_permanents(filter: &ObjectFilter) -> String {
    // Damage is only dealt to permanents on the battlefield, so the zone
    // goes unstated.
    let mut permanents = filter.clone();
    if permanents.zone == Some(Zone::Battlefield) {
        permanents.zone = None;
    }
    pluralize_noun_phrase(&describe_for_each_filter(&permanents))
}

pub(crate) fn describe_prevention_target(target: &crate::prevention::PreventionTarget) -> String {
    match target {
        crate::prevention::PreventionTarget::Player(_) => "that player".to_string(),
        crate::prevention::PreventionTarget::Permanent(_) => "that permanent".to_string(),
        crate::prevention::PreventionTarget::PermanentsMatching(filter) => {
            if filter.source {
                filter.description()
            } else if let Some(crate::target::SourceReferenceSurface::ThisPermanentType(surface)) =
                filter.source_surface.as_ref()
                && filter.tagged_constraints.iter().any(|constraint| {
                    constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                })
            {
                // A back-reference to one earlier-chosen object keeps its
                // authored demonstrative ("that creature").
                surface.clone()
            } else {
                describe_prevention_matching_permanents(filter)
            }
        }
        crate::prevention::PreventionTarget::YouAndPermanentsMatching(filter) => format!(
            "you and {}",
            describe_prevention_matching_permanents(filter)
        ),
        crate::prevention::PreventionTarget::Players => "players".to_string(),
        crate::prevention::PreventionTarget::You => "you".to_string(),
        crate::prevention::PreventionTarget::YouAndPermanentsYouControl => {
            "you and permanents you control".to_string()
        }
        crate::prevention::PreventionTarget::All => "all players and permanents".to_string(),
    }
}

/// A restriction whose subject is a pure "it"/"them" back-reference (the
/// object a trigger or prior clause introduced, tagged IsTaggedObject with
/// __it__) should render the pronoun, not the generic "permanent" its bare
/// filter description would produce. Returns None for any filter carrying
/// additional identifying constraints (a real filtered restriction).
/// A restriction over a previously tagged set authored as "those creatures"
/// distributes over its members: "each of those creatures".
fn tagged_set_backref_subject(filter: &ObjectFilter) -> Option<String> {
    let [constraint] = filter.tagged_constraints.as_slice() else {
        return None;
    };
    if constraint.relation != crate::filter::TaggedOpbjectRelation::IsTaggedObject
        || !filter.has_plural_object_noun_surface()
        || !filter.subtypes.is_empty()
        || filter.controller.is_some()
        || filter.source
    {
        return None;
    }
    Some(format!(
        "each of those {}s",
        untap_restriction_filter_noun(filter)
    ))
}

fn restriction_backref_subject(filter: &ObjectFilter) -> Option<String> {
    // Exactly one IsTaggedObject __it__ constraint and no identifying
    // characteristics (types, colors, zone, controller, etc.) — a pure
    // back-reference to the object a trigger/prior clause introduced.
    let it_only = filter.tagged_constraints.len() == 1
        && filter.tagged_constraints.iter().all(|c| {
            c.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                && matches!(c.tag.as_str(), "__it__" | "it" | "triggering")
        })
        && filter.card_types.is_empty()
        && filter.subtypes.is_empty()
        && filter.supertypes.is_empty()
        && filter.colors.is_none()
        && filter.controller.is_none()
        && filter.owner.is_none()
        && filter.any_of.is_empty()
        && !filter.source;
    if it_only {
        return Some("It".to_string());
    }
    declared_tag_backref_subject(filter)
}

/// A bare reference to the objects a tagged instruction acted on ("That
/// creature can't block this turn").
fn declared_tag_backref_subject(filter: &ObjectFilter) -> Option<String> {
    let [constraint] = filter.tagged_constraints.as_slice() else {
        return None;
    };
    let mut rest = filter.clone();
    rest.tagged_constraints.clear();
    (constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
        && rest == ObjectFilter::default())
    .then(|| declared_tag_target_subject(constraint.tag.as_str()))
    .flatten()
}

/// "Triggered abilities you control can't cause you to sacrifice creature
/// tokens you control" and its exile counterpart.
fn describe_ability_kind_cause_protection(
    filter: &crate::target::ObjectFilter,
    cause: &ironsmith_core::CauseFilter,
    action: &str,
) -> String {
    let abilities = match cause.ability_kind {
        Some(ironsmith_core::CauseAbilityKindFilter::ChampionTrigger) => "Champion triggered abilities",
        Some(ironsmith_core::CauseAbilityKindFilter::Activated) => "Activated abilities",
        Some(ironsmith_core::CauseAbilityKindFilter::ActivatedKeywordCost(_)) => "Activated keyword ability costs",
        Some(ironsmith_core::CauseAbilityKindFilter::ModularTrigger) => {
            "Modular triggered abilities"
        }
        Some(ironsmith_core::CauseAbilityKindFilter::Triggered) | None => "Triggered abilities",
    };
    let controller = match cause.controller_filter {
        Some(ironsmith_core::ControllerFilter::You) => " you control",
        Some(ironsmith_core::ControllerFilter::Opponent) => " your opponents control",
        _ => "",
    };
    format!(
        "{abilities}{controller} can't cause you to {action} {}",
        filter.description()
    )
}

/// Every permanent of one card type, optionally scoped to a controller:
/// "creatures", "artifacts you control", "creatures your opponents control".
pub(crate) fn describe_plural_card_type_set(filter: &ObjectFilter) -> Option<String> {
    let mut bare = filter.clone();
    if !matches!(bare.zone, None | Some(Zone::Battlefield)) {
        return None;
    }
    bare.zone = None;
    let scope = match bare.controller.take() {
        None => "",
        Some(PlayerFilter::You) => " you control",
        Some(PlayerFilter::Opponent) => " your opponents control",
        Some(_) => return None,
    };
    let [card_type] = bare.card_types.as_slice() else {
        return None;
    };
    let card_type = *card_type;
    bare.card_types.clear();
    // Authored surface choices (plural noun, set quantifier) don't change
    // the set.
    bare.union_surface = Default::default();
    (bare == ObjectFilter::default()).then(|| format!("{}{scope}", card_type.plural_name()))
}

/// A filter whose only requirement is the creature card type.
pub(crate) fn filter_is_bare_creature(filter: &ObjectFilter) -> bool {
    if filter.card_types.as_slice() != [CardType::Creature] {
        return false;
    }
    let mut rest = filter.clone();
    rest.card_types.clear();
    if rest.zone == Some(Zone::Battlefield) {
        rest.zone = None;
    }
    rest.union_surface = Default::default();
    rest == ObjectFilter::default()
}

/// Whether `filter` reads as the generic class noun alone ("permanent"): it
/// names no type, determiner or qualifier of its own.
fn filter_reads_as_bare_permanent(filter: &ObjectFilter) -> bool {
    let phrase = filter.describe();
    phrase.generic_head() == Some(ironsmith_core::filter_model::FilterHeadNoun::Permanent)
        && phrase.indefinite_article().is_none()
        && phrase.exclusion().is_none()
        && !phrase.is_target()
        && phrase.after_leading_head().is_some_and(str::is_empty)
}

pub(crate) fn describe_restriction(restriction: &crate::effect::Restriction) -> String {
    match restriction {
        crate::effect::Restriction::CastOrActivatePayments { player, pay_life, sacrifice, exempt_mana_abilities } => {
            let mut components = Vec::new();
            if *pay_life { components.push("pay life".to_string()); }
            if let Some(filter) = sacrifice { components.push(format!("sacrifice {}", pluralize_noun_phrase(&filter.description()))); }
            let abilities = if *exempt_mana_abilities {
                "to activate abilities that aren't mana abilities"
            } else {
                "activate abilities"
            };
            format!("{} can't {} to cast spells or {abilities}", describe_player_set_filter(player), components.join(" or "))
        }

        crate::effect::Restriction::AdditionalLandPlays(filter, count) => {
            if *count == u32::MAX {
                format!(
                    "{} may play any number of lands",
                    describe_player_set_filter(filter)
                )
            } else if *count == 1 {
                format!(
                    "{} may play an additional land",
                    describe_player_set_filter(filter)
                )
            } else {
                format!(
                    "{} may play {} additional lands",
                    describe_player_set_filter(filter),
                    small_number_word(*count).unwrap_or_else(|| count.to_string())
                )
            }
        }
        crate::effect::Restriction::AttackPermanents {
            attackers,
            permanents,
        } => format!(
            "{} can't attack {}",
            pluralize_relative_object_phrase(&attackers.description()),
            pluralize_relative_object_phrase(&permanents.description())
        ),
        crate::effect::Restriction::ActivateAbilities(filter) => {
            format!("{} can't activate abilities", describe_player_set_filter(filter))
        }
        crate::effect::Restriction::DrawFromBottom(filter) => {
            let (subject, library) = if matches!(filter, PlayerFilter::You) {
                ("You".to_string(), "your library")
            } else {
                (describe_player_set_filter(filter), "their library")
            };
            format!("{subject} draw cards from the bottom of {library} rather than the top")
        }
        crate::effect::Restriction::NoMaximumHandSize(filter) => {
            let subject = describe_player_set_filter(filter);
            let verb = if matches!(
                filter,
                PlayerFilter::You
                    | PlayerFilter::Opponent
                    | PlayerFilter::Any
                    | PlayerFilter::NotYou
                    | PlayerFilter::Teammate
            ) {
                "have"
            } else {
                "has"
            };
            format!("{subject} {verb} no maximum hand size")
        }
        crate::effect::Restriction::ReduceMaximumHandSize(filter, amount) => {
            let owner = describe_possessive_player_filter(filter);
            let amount = small_number_word(*amount).unwrap_or_else(|| amount.to_string());
            format!("{owner} maximum hand size is reduced by {amount}")
        }
        crate::effect::Restriction::GainLife(filter) => {
            format!("{} can't gain life", describe_player_set_filter(filter))
        }
        crate::effect::Restriction::LoseUnspentMana(filter, color) => {
            let subject = describe_player_set_filter(filter);
            let dont = if matches!(filter, PlayerFilter::You | PlayerFilter::Any) {
                "don't"
            } else {
                "doesn't"
            };
            let subject = format!("{subject} {dont}");
            match color {
                Some(color) => format!(
                    "{subject} lose unspent {} mana as steps and phases end",
                    color.name()
                ),
                None => format!("{subject} lose unspent mana as steps and phases end"),
            }
        }
        crate::effect::Restriction::SearchOwnLibraryFromOwnEffects(filter) => format!(
            "Spells and abilities {} control can't cause their controller to search their library",
            describe_player_set_filter(filter)
        ),
        crate::effect::Restriction::MoveBetweenZones { from, to, initial_state, cards_only } => {
            let condition = initial_state.map(|(zone, face_down)| format!(" that began the game {} in {zone:?}", if face_down {"face down"} else {"face up"})).unwrap_or_default();
            format!("Players can't move {}{condition} from {from:?}{}", if *cards_only {"cards"} else {"objects"}, to.map(|zone|format!(" to {zone:?}")).unwrap_or_default())
        }
        crate::effect::Restriction::SearchLibraries(filter) => {
            format!(
                "{} can't search libraries",
                describe_player_set_filter(filter)
            )
        }
        crate::effect::Restriction::PlayLandsMatching(player, filter) => {
            // Only lands are played (CR 305.1): an unqualified filter is
            // "lands", and a graveyard origin reads "from graveyards".
            let lands = if *filter == ObjectFilter::default() {
                "lands".to_string()
            } else {
                // Lands played from every graveyard are a plural origin the
                // core describes with its plural noun ("land cards from
                // graveyards", Tomik).
                if filter.zone == Some(Zone::Graveyard)
                    && filter.owner.is_none()
                    && !filter.single_graveyard
                {
                    let description =
                        ironsmith_core::filter_model::with_plural_origin_collection_description(
                            || filter.description(),
                        );
                    strip_indefinite_article(description.trim()).to_string()
                } else {
                    let description = filter.description();
                    pluralize_noun_phrase(strip_indefinite_article(description.trim()))
                }
            };
            format!("{} can't play {lands}", describe_player_set_filter(player))
        }
        // "Players can't activate planeswalkers' loyalty abilities." (The
        // Immortal Sun): every planeswalker's loyalty abilities are locked.
        crate::effect::Restriction::ActivateLoyaltyAbilitiesOf(filter)
            if filter.card_types.as_slice() == [crate::types::CardType::Planeswalker]
                && {
                    let mut rest = filter.clone();
                    rest.card_types.clear();
                    rest.zone = None;
                    if rest.controller == Some(PlayerFilter::Any) {
                        rest.controller = None;
                    }
                    rest == ObjectFilter::default()
                } =>
        {
            "players can't activate planeswalkers' loyalty abilities".to_string()
        }
        crate::effect::Restriction::ActivateLoyaltyAbilitiesOf(filter) => format!(
            "loyalty abilities of {} can't be activated",
            filter.description()
        ),
        crate::effect::Restriction::ActivateKeywordAbilitiesOf { filter, keyword } => {
            let keyword = match keyword {
                ironsmith_core::ActivatedAbilityKeyword::Equip => "equip",
                ironsmith_core::ActivatedAbilityKeyword::PowerUp => "power-up",
                ironsmith_core::ActivatedAbilityKeyword::ClassLevel(_) => "level",
                ironsmith_core::ActivatedAbilityKeyword::Cycling => "cycling",
                ironsmith_core::ActivatedAbilityKeyword::Ninjutsu => "ninjutsu",
                ironsmith_core::ActivatedAbilityKeyword::Boast => "boast",
                ironsmith_core::ActivatedAbilityKeyword::Exhaust => "exhaust",
                ironsmith_core::ActivatedAbilityKeyword::Craft => "craft",
                ironsmith_core::ActivatedAbilityKeyword::Encore => "encore",
                ironsmith_core::ActivatedAbilityKeyword::Fortify => "fortify",
                ironsmith_core::ActivatedAbilityKeyword::Grouped { family, group, step, rule } => return format!("the {rule:?} ability in family {family}, group {group}, at step {step} of {} can't be activated", filter.description()),
            };
            if *filter == crate::target::ObjectFilter::default() {
                format!("{keyword} abilities can't be activated")
            } else {
                format!("{keyword} abilities of {} can't be activated", filter.description())
            }
        }
        crate::effect::Restriction::CastSpellsMatching(filter, spell_filter) => format!(
            "{} can't cast {}",
            describe_player_set_filter(filter),
            describe_cast_ban_spell_filter(spell_filter)
        ),
        crate::effect::Restriction::CastSpellsOnlyAsSorcery(filter) => format!(
            "{} can cast spells only any time they could cast a sorcery",
            describe_player_set_filter(filter)
        ),
        crate::effect::Restriction::ActivateNonManaAbilities(filter) => {
            format!(
                "{} can't activate abilities that aren't mana abilities",
                describe_player_set_filter(filter)
            )
        }
        crate::effect::Restriction::DamageAsThoughInfect(filter) => {
            let player = describe_player_set_filter(filter);
            let object = player;
            format!("All damage is dealt to {object} as though its source had infect")
        }
        crate::effect::Restriction::ActivateNonManaNonLoyaltyAbilities(filter) => {
            format!(
                "{} can't activate abilities that aren't mana abilities or loyalty abilities",
                describe_player_set_filter(filter)
            )
        }
        crate::effect::Restriction::ActivateAbilitiesOf(filter)
            if describe_plural_card_type_set(filter).is_some() =>
        {
            format!(
                "activated abilities of {} can't be activated",
                describe_plural_card_type_set(filter).unwrap_or_default()
            )
        }
        crate::effect::Restriction::ActivateAbilitiesOf(filter) => {
            let description = filter.description();
            let subject = description.as_str();
            let subject = if filter_reads_as_bare_permanent(filter)
                && filter
                    .tagged_constraints
                    .iter()
                    .any(|constraint| constraint.relation == TaggedOpbjectRelation::IsTaggedObject)
            {
                "that permanent"
            } else {
                subject
            };
            // A typeless filter with no zone matches every object that has
            // abilities, as Oracle's "sources" (Phyrexian Revoker).
            if ironsmith_core::semantic_audit::semantic_audit_active()
                && filter.zone.is_none()
                && filter.card_types.is_empty()
                && let Some(rest) = subject
                    .strip_prefix("a permanent with ")
            {
                return format!("activated abilities of sources with {rest} can't be activated");
            }
            format!("activated abilities of {} can't be activated", subject)
        }
        crate::effect::Restriction::ActivateTapAbilitiesOf(filter) => {
            let description = filter.description();
            let subject = description.as_str();
            format!(
                "activated abilities with {{T}} in their costs of {} can't be activated",
                subject
            )
        }
        crate::effect::Restriction::ActivateNonManaAbilitiesOf(filter) => {
            let description = filter.description();
            let subject = description.as_str();
            let subject = if filter_reads_as_bare_permanent(filter)
                && filter
                    .tagged_constraints
                    .iter()
                    .any(|constraint| constraint.relation == TaggedOpbjectRelation::IsTaggedObject)
            {
                "that permanent"
            } else {
                subject
            };
            // An audit reads the printed exception: "Activated abilities of
            // lands your opponents control can't be activated unless
            // they're mana abilities."
            if ironsmith_core::semantic_audit::semantic_audit_active() {
                let subject = if ["enchanted ", "equipped ", "that ", "this "]
                    .iter()
                    .any(|determiner| subject.starts_with(determiner))
                {
                    subject.to_string()
                } else if let Some(plural) = describe_plural_card_type_set(filter) {
                    // "lands your opponents control" (Sharkey, Tyrant of the
                    // Shire): the set of every such permanent.
                    plural
                } else {
                    pluralize_relative_object_phrase(strip_indefinite_article(subject))
                };
                return format!(
                    "activated abilities of {subject} can't be activated unless they're mana abilities"
                );
            }
            format!(
                "non-mana activated abilities of {} can't be activated",
                subject
            )
        }
        crate::effect::Restriction::CastMoreThanOneSpellEachTurn(filter, spell_filter) => format!(
            "{} can't cast more than one {} each turn",
            // Oracle words the every-player limit "Each player can't cast
            // more than one spell each turn" (Rule of Law, Arcane Laboratory).
            if ironsmith_core::semantic_audit::semantic_audit_active()
                && *filter == PlayerFilter::Any
            {
                "Each player".to_string()
            } else {
                describe_player_set_filter(filter)
            },
            describe_cast_limit_spell_filter(spell_filter)
        ),
        crate::effect::Restriction::CastMoreThanNSpellsEachTurn {
            player,
            spells,
            maximum,
            beyond_spells_already_cast: true,
        } => {
            let spell = describe_cast_limit_spell_filter(spells);
            format!(
                "{} can cast only {} more {}",
                describe_player_set_filter(player),
                if *maximum == 1 { "one".to_string() } else { maximum.to_string() },
                if *maximum == 1 { spell } else { pluralize_cast_spell_description(&spell) }
            )
        }
        crate::effect::Restriction::CastMoreThanNSpellsEachTurn {
            player,
            spells,
            maximum,
            beyond_spells_already_cast: false,
        } => format!(
            "{} can cast no more than {} {} each turn",
            describe_player_set_filter(player),
            maximum,
            pluralize_cast_spell_description(&describe_cast_limit_spell_filter(spells))
        ),
        crate::effect::Restriction::DrawCards(filter) => {
            format!("{} can't draw cards", describe_player_set_filter(filter))
        }
        crate::effect::Restriction::DrawExtraCards(filter) => {
            // CR 121.2-style limit: an "extra" card is any after the first
            // drawn that turn.
            format!(
                "{} can't draw more than one card each turn",
                describe_player_set_filter(filter)
            )
        }
        crate::effect::Restriction::PoisonCounters(filter) => {
            format!(
                "{} can't get poison counters",
                describe_player_set_filter(filter)
            )
        }
        crate::effect::Restriction::GetCounters(filter) => {
            format!("{} can't get counters", describe_player_set_filter(filter))
        }
        crate::effect::Restriction::RadiationGainsLife(filter) => match filter {
            PlayerFilter::You => "You gain life rather than lose life from radiation".to_string(),
            _ => format!(
                "{} gain life rather than lose life from radiation",
                describe_player_set_filter(filter)
            ),
        },
        crate::effect::Restriction::LoseLife(filter) => {
            format!("{} can't lose life", describe_player_set_filter(filter))
        }
        crate::effect::Restriction::DamageCauseLifeLoss(filter) => match filter {
            PlayerFilter::You => "damage doesn't cause you to lose life".to_string(),
            PlayerFilter::Any => "damage doesn't cause players to lose life".to_string(),
            PlayerFilter::IteratedPlayer => {
                "damage doesn't cause that player to lose life".to_string()
            }
            _ => format!(
                "damage doesn't cause {} to lose life",
                describe_player_filter(filter)
            ),
        },
        crate::effect::Restriction::DamageReduceLifeBelowOne(filter) => {
            let (subject, pronoun) = match filter {
                PlayerFilter::You => ("your".to_string(), "it"),
                _ => (describe_possessive_player_filter(filter), "it"),
            };
            format!(
                "damage that would reduce {subject} life total to less than 1 reduces {pronoun} to 1 instead"
            )
        }
        crate::effect::Restriction::DamageReduceLifeBelow { player, floor } => {
            let subject = match player {
                PlayerFilter::You => "your".to_string(),
                _ => describe_possessive_player_filter(player),
            };
            format!(
                "damage that would reduce {subject} life total to less than {floor} reduces it to {floor} instead"
            )
        }
        crate::effect::Restriction::ChangeLifeTotal(PlayerFilter::You) => {
            "your life total can't change".to_string()
        }
        crate::effect::Restriction::ChangeLifeTotal(filter) => {
            format!(
                "{} can't have life total changed",
                describe_player_set_filter(filter)
            )
        }
        crate::effect::Restriction::LoseGameForZeroLife(filter) => {
            format!(
                "{} don't lose the game for having 0 or less life",
                describe_player_set_filter(filter)
            )
        }
        crate::effect::Restriction::LoseGame(filter) => {
            format!("{} can't lose the game", describe_player_set_filter(filter))
        }
        crate::effect::Restriction::WinGame(filter) => {
            format!("{} can't win the game", describe_player_set_filter(filter))
        }
        crate::effect::Restriction::VentureMoreThanOnceEachTurn(filter) => {
            format!(
                "{} can't venture into the dungeon more than once each turn",
                describe_player_set_filter(filter)
            )
        }
        crate::effect::Restriction::BlockWithMoreThan { player, maximum } => {
            let noun = if *maximum == 1 { "creature" } else { "creatures" };
            let count = if *maximum == 1 { "one".to_string() } else { maximum.to_string() };
            format!(
                "{} can't block with more than {count} {noun}",
                describe_player_set_filter(player),
            )
        }
        crate::effect::Restriction::BecomeMonarch(filter) => {
            format!(
                "{} can't become the monarch",
                describe_player_set_filter(filter)
            )
        }
        crate::effect::Restriction::PreventDamageFrom {
            sources,
            combat_only,
        } => {
            let kind = if *combat_only {
                "combat damage"
            } else {
                "damage"
            };
            let source = if let Some(surface) = sources.source_surface.as_ref() {
                describe_source_reference_surface_text(surface)
            } else {
                sources.description()
            };
            format!("{kind} that would be dealt by {source} can't be prevented")
        }
        crate::effect::Restriction::PreventDamageTo {
            recipients,
            or_redirected,
        } => {
            let recipient = describe_prior_effect_tagged_filter_surface(recipients)
                .unwrap_or_else(|| recipients.description());
            if *or_redirected {
                format!(
                    "damage that would be dealt to {recipient} can't be prevented or dealt instead to another permanent or player"
                )
            } else {
                format!("damage that would be dealt to {recipient} can't be prevented")
            }
        }
        crate::effect::Restriction::PreventDamageFromTo {
            sources,
            recipients,
            or_redirected,
        } => {
            let source = if let Some(surface) = sources.source_surface.as_ref() {
                describe_source_reference_surface_text(surface)
            } else {
                sources.description()
            };
            let recipient = recipients.description();
            if *or_redirected {
                format!(
                    "if {source} would deal damage to {recipient}, that damage can't be prevented or dealt instead to another permanent or player"
                )
            } else {
                format!(
                    "if {source} would deal damage to {recipient}, that damage can't be prevented"
                )
            }
        }
        crate::effect::Restriction::SetSchemesInMotion => "schemes can't be set in motion".to_string(),
        crate::effect::Restriction::PreventDamage => "damage can't be prevented".to_string(),
        crate::effect::Restriction::PreventCombatDamage => {
            "combat damage can't be prevented".to_string()
        }
        crate::effect::Restriction::AllDamageAsThoughWither => {
            "All damage is dealt as though its source had wither".to_string()
        }
        crate::effect::Restriction::Attack(filter) => {
            // A player's creatures as a set, with no authored creature noun,
            // is the player attacking at all: "they can't attack this turn"
            // (Peace in Our Time; CR 508.1a).
            if let Some(player) = filter.controller.as_ref()
                && matches!(filter.zone, None | Some(crate::zone::Zone::Battlefield))
                && filter.card_types.as_slice() == [crate::types::CardType::Creature]
                && !filter.has_plural_object_noun_surface()
                && {
                    let mut rest = filter.clone();
                    rest.zone = None;
                    rest.controller = None;
                    rest.card_types.clear();
                    rest == crate::target::ObjectFilter::default()
                }
            {
                return format!("{} can't attack", describe_player_filter(player));
            }
            let subject = restriction_backref_subject(filter).unwrap_or_else(|| {
                let description = filter.description();
                // "This turn and next turn, creatures can't attack" (Peace
                // Talks): an authored plural set stays plural.
                if filter.has_plural_object_noun_surface() && filter_is_bare_creature(filter) {
                    "creatures".to_string()
                } else {
                    description
                }
            });
            format!("{subject} can't attack")
        }
        crate::effect::Restriction::AttackPlayerOrPlaneswalkersControlledBy {
            attackers,
            player,
        }
        | crate::effect::Restriction::AttackPlayerOrPermanentsControlledBy {
            attackers,
            player,
        } => {
            let controlled_noun = if matches!(
                restriction,
                crate::effect::Restriction::AttackPlayerOrPermanentsControlledBy { .. }
            ) {
                "permanents"
            } else {
                "planeswalkers"
            };
            // "That player can't attack you or planeswalkers you control"
            // (Willie Lumpkin): every creature the damaged player controls.
            let damaged_players_creatures = {
                let mut rest = attackers.clone();
                rest.zone = None;
                rest.card_types.clear();
                rest.controller = None;
                rest.union_surface = Default::default();
                attackers.card_types.as_slice() == [crate::types::CardType::Creature]
                    && attackers.controller == Some(PlayerFilter::DamagedPlayer)
                    && matches!(attackers.zone, None | Some(crate::zone::Zone::Battlefield))
                    && rest == crate::target::ObjectFilter::default()
            };
            // "they can't attack you ..." (Sandswirl Wanderglyph): every
            // creature controlled by the player whose spell triggered.
            let triggering_controllers_creatures = {
                let mut rest = attackers.clone();
                rest.zone = None;
                rest.card_types.clear();
                rest.controller = None;
                rest.union_surface = Default::default();
                attackers.card_types.as_slice() == [crate::types::CardType::Creature]
                    && matches!(
                        &attackers.controller,
                        Some(PlayerFilter::ControllerOf(crate::filter::ObjectRef::Tagged(tag)))
                            if tag.as_str() == "triggering"
                    )
                    && matches!(attackers.zone, None | Some(crate::zone::Zone::Battlefield))
                    && rest == crate::target::ObjectFilter::default()
            };
            let attacker_text = if damaged_players_creatures {
                "that player".to_string()
            } else if triggering_controllers_creatures {
                "they".to_string()
            } else if attackers
                == &crate::target::ObjectFilter::creature()
                    .controlled_by(PlayerFilter::IteratedPlayer)
            {
                "creatures that player controls".to_string()
            } else if let Some(each_of_those) = tagged_set_backref_subject(attackers) {
                each_of_those
            } else {
                attackers.description()
            };
            let planeswalker_controller = match player {
                PlayerFilter::You => "you control".to_string(),
                PlayerFilter::Opponent => "your opponents control".to_string(),
                PlayerFilter::Any => "players control".to_string(),
                PlayerFilter::IteratedPlayer => "that player controls".to_string(),
                PlayerFilter::Target(inner) if inner.as_ref() == &PlayerFilter::You => {
                    "you control".to_string()
                }
                _ => format!("{} controls", describe_player_filter(player)),
            };
            format!(
                "{} can't attack {} or {controlled_noun} {}",
                attacker_text,
                describe_player_filter(player),
                planeswalker_controller
            )
        }
        crate::effect::Restriction::AttackPlayer { attackers, player }
            if attackers
                == &crate::target::ObjectFilter::creature().controlled_by(PlayerFilter::You)
                && *player != PlayerFilter::You =>
        {
            // "You can't attack that player this turn" (Call for Aid): only
            // creatures you control can attack on your behalf.
            format!("You can't attack {}", describe_player_filter(player))
        }
        crate::effect::Restriction::AttackPlayer { attackers, player }
            if *player == PlayerFilter::You
                // A single excluded keyword reads "Creatures without flying
                // can't attack you" (Form of the Dragon); the "except by"
                // form lists two or more.
                && attackers.excluded_static_abilities.len()
                    + attackers.excluded_ability_markers.len()
                    >= 2
                && {
                    let mut rest = attackers.clone();
                    rest.excluded_static_abilities.clear();
                    rest.excluded_ability_markers.clear();
                    rest == crate::target::ObjectFilter::creature()
                } =>
        {
            // "you can't be attacked except by creatures with flying and/or
            // islandwalk" (Island Sanctuary).
            let mut labels = attackers
                .excluded_static_abilities
                .iter()
                .filter_map(|ability| ironsmith_core::describe_filter_static_ability(*ability))
                .map(str::to_string)
                .collect::<Vec<_>>();
            labels.extend(
                attackers
                    .excluded_ability_markers
                    .iter()
                    .map(|marker| marker.to_ascii_lowercase()),
            );
            format!(
                "you can't be attacked except by creatures with {}",
                labels.join(" and/or ")
            )
        }
        crate::effect::Restriction::AttackPlayer { attackers, player } => {
            let attacker_text = if attackers == &crate::target::ObjectFilter::creature() {
                "creatures".to_string()
            } else if attackers
                == &crate::target::ObjectFilter::creature()
                    .controlled_by(PlayerFilter::IteratedPlayer)
            {
                "creatures that player controls".to_string()
            } else if attackers.tagged_constraints.len() == 1
                && attackers.tagged_constraints.iter().all(|constraint| {
                    constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                        && matches!(constraint.tag.as_str(), "enchanted" | "equipped")
                })
            {
                // The one object an Aura or Equipment is attached to stays
                // singular: "Enchanted creature can't attack you" (Fealty to
                // the Realm).
                attackers.description()
            } else {
                pluralize_relative_object_phrase(&attackers.description())
            };
            format!(
                "{attacker_text} can't attack {}",
                describe_player_filter(player)
            )
        }
        crate::effect::Restriction::AttackYouUnlessControllerPaysPerAttacker(
            generic_mana,
            covers_planeswalkers,
        ) => {
            if *covers_planeswalkers {
                format!(
                    "Creatures can't attack you or planeswalkers you control unless their controller pays {{{generic_mana}}} for each of those creatures"
                )
            } else {
                format!(
                    "Creatures can't attack you unless their controller pays {{{generic_mana}}} for each of those creatures"
                )
            }
        }
        crate::effect::Restriction::AttackTax(rule) => {
            use ironsmith_core::value_model::AttackTaxDefenders;
            let subject = pluralize_relative_object_phrase(&rule.attackers.description());
            let (scope, per) = match rule.defenders {
                AttackTaxDefenders::Controller => ("attack you", "for each of those creatures"),
                AttackTaxDefenders::ControllerOrPlaneswalkers => (
                    "attack you or planeswalkers you control",
                    "for each of those creatures",
                ),
                AttackTaxDefenders::ControllerPlaneswalkers => (
                    "attack planeswalkers you control",
                    "for each creature they control that's attacking a planeswalker you control",
                ),
                AttackTaxDefenders::Anyone => {
                    ("attack", "for each attacking creature they control")
                }
            };
            let mut payments = Vec::new();
            if !matches!(rule.mana_per_attacker, Value::Fixed(0)) {
                payments.push(format!("{{{}}}", describe_value(&rule.mana_per_attacker)));
            }
            if rule.life_per_attacker > 0 {
                payments.push(format!("{} life", rule.life_per_attacker));
            }
            format!(
                "{subject} can't {scope} unless their controller pays {} {per}",
                payments.join(" and ")
            )
        }
        crate::effect::Restriction::AttackAlone(filter) => {
            format!("{} can't attack alone", filter.description())
        }
        crate::effect::Restriction::AttackOnlyAlone(filter) => {
            format!("{} can only attack alone", filter.description())
        }
        crate::effect::Restriction::AttackOnlyNearestOpponentInChosenDirection { .. } => {
            "Each player may attack only the nearest opponent in the last chosen direction and planeswalkers controlled by that opponent".to_string()
        }
        crate::effect::Restriction::Block(filter) => {
            let subject =
                restriction_backref_subject(filter).unwrap_or_else(|| filter.description());
            format!("{subject} can't block")
        }
        crate::effect::Restriction::BlockSpecificAttacker { blockers, attacker } => {
            // A back-referenced blocker ("Target creature can't block this
            // creature this turn") keeps the blocker as the subject.
            if (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields { source_surface: None, ..ironsmith_core::filter_model::ObjectFilterFields::from(attacker.clone()) }))
                == ObjectFilter::source()
                && !blockers.tagged_constraints.iter().any(|constraint| {
                    constraint.relation == crate::target::TaggedOpbjectRelation::IsTaggedObject
                })
                // "Creatures without defender can't block this creature".
                && blockers.excluded_static_abilities.is_empty()
            {
                let subject = attacker
                    .source_surface
                    .as_ref()
                    .map(|surface| surface.display_text().to_string())
                    .unwrap_or_else(|| {
                        ironsmith_core::filter_model::source_self_reference("this creature")
                            .to_string()
                    });
                return format!(
                    "{} can't be blocked by {}",
                    capitalize_first(&subject),
                    crate::compiled_text::pluralize_noun_phrase(&blockers.description())
                );
            }
            // "It can't be blocked by creatures of that color this turn"
            // (Skrelv, Defector Mite): a back-referenced attacker is the
            // subject, not an object of the blockers.
            if attacker.tagged_constraints.iter().any(|constraint| {
                constraint.relation == crate::target::TaggedOpbjectRelation::IsTaggedObject
            }) && filter_reads_as_bare_permanent(attacker)
            {
                return format!(
                    "It can't be blocked by {}",
                    crate::compiled_text::pluralize_noun_phrase(&blockers.description())
                );
            }
            // "This creature can't be blocked except by creatures with
            // defender" / "Enchanted creature can't be blocked except by
            // artifact creatures and/or white creatures": blockers narrowed
            // only by exclusions read as the exception those leave open.
            if let Some(allowed) = describe_block_exception_allowed(blockers) {
                let attacker_text = attacker.description();
                let attacker_text = attacker_text.trim();
                let bare = strip_indefinite_article(attacker_text);
                let subject = if bare.len() != attacker_text.len() {
                    pluralize_noun_phrase(bare)
                } else {
                    attacker_text.to_string()
                };
                return format!(
                    "{} can't be blocked except by {allowed}",
                    capitalize_first(&subject)
                );
            }
            format!(
                "{} can't block {}",
                blockers.description(),
                attacker.description()
            )
        }
        crate::effect::Restriction::MustBlockSpecificAttacker { blockers, attacker } => {
            // "It blocks each attacking creature this turn if able" (Blaze of
            // Glory): a back-referenced blocker owes a block to every attacker.
            let back_referenced_blocker = blockers.tagged_constraints.iter().any(|constraint| {
                constraint.relation == crate::target::TaggedOpbjectRelation::IsTaggedObject
            }) && filter_reads_as_bare_permanent(blockers);
            if back_referenced_blocker && attacker.attacking {
                return format!(
                    "It blocks each {} if able",
                    attacker.describe().without_article()
                );
            }
            // Lure on one earlier-chosen creature: "all creatures able to
            // block it do so".
            if let [constraint] = attacker.tagged_constraints.as_slice()
                && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                && attacker.card_types.is_empty()
                && attacker.subtypes.is_empty()
                && attacker.controller.is_none()
                && !attacker.source
            {
                if filter_is_bare_creature(blockers) {
                    return "All creatures able to block it do so".to_string();
                }
                // "All creatures your opponents control able to block that
                // creature this turn do so": the same lure over a narrowed
                // class of blockers.
                if blockers.tagged_constraints.is_empty()
                    && !blockers.source
                    && blockers.card_types.as_slice() == [crate::types::CardType::Creature]
                {
                    return format!(
                        "All {} able to block that creature do so",
                        pluralize_relative_object_phrase(strip_indefinite_article(
                            &blockers.description()
                        ))
                    );
                }
            }
            format!(
                "{} must block {} if able",
                blockers.description(),
                attacker.description()
            )
        }
        crate::effect::Restriction::MustBlock(filter)
        | crate::effect::Restriction::MustAttack(filter) => {
            let verb = if matches!(restriction, crate::effect::Restriction::MustBlock(_)) {
                "block"
            } else {
                "attack"
            };
            // A definite subject names one object ("Enchanted creature
            // attacks each combat if able"); a class reads in the plural.
            let description = filter.description();
            if ["enchanted ", "equipped ", "this ", "that "]
                .iter()
                .any(|determiner| description.starts_with(determiner))
            {
                let subject = description
                    .to_string();
                format!("{subject} {verb}s each combat if able")
            } else {
                format!(
                    "{} {verb} each combat if able",
                    crate::compiled_text::pluralize_noun_phrase(&description),
                )
            }
        }
        crate::effect::Restriction::MustAttackPlayer { attackers, player } => {
            format!("{} if able", describe_must_attack_player_requirement(attackers, player))
        }
        crate::effect::Restriction::MustAttackPermanents {
            attackers,
            permanents,
        } => {
            // "Up to one target creature an opponent controls attacks Gideon
            // ... if able" (Gideon, Battle-Forged): a back-reference to the
            // chosen creature stays singular.
            let tagged_it = matches!(
                attackers.tagged_constraints.as_slice(),
                [constraint] if constraint.relation
                    == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                    && matches!(constraint.tag.as_str(), "__it__" | "it")
            );
            if let Some(subject) = restriction_backref_subject(attackers).or_else(|| {
                tagged_it.then(|| {
                    if attackers.card_types.as_slice() == [crate::types::CardType::Creature] {
                        "That creature".to_string()
                    } else {
                        "It".to_string()
                    }
                })
            }) {
                format!("{subject} attacks {} if able", permanents.description())
            } else {
                format!(
                    "{} attack {} if able",
                    pluralize_relative_object_phrase(&attackers.description()),
                    permanents.description()
                )
            }
        }
        crate::effect::Restriction::MustBeBlockedBy { attacker, blockers } => {
            let subject = attacker.description();
            let blockers = blockers.description();
            format!(
                "{subject} must be blocked by {} if able",
                with_indefinite_article(strip_indefinite_article(&blockers))
            )
        }
        crate::effect::Restriction::MustBeBlocked(filter) => {
            format!("{} must be blocked if able", filter.description())
        }
        crate::effect::Restriction::MustBeBlockedByAtLeast { attacker, minimum } => format!(
            "{} must be blocked by {} or more creatures if able",
            attacker.description(),
            ironsmith_core::cardinal_word(*minimum as u32).unwrap_or_else(|| minimum.to_string())
        ),
        crate::effect::Restriction::BlockAlone(filter) => {
            format!("{} can't block alone", filter.description())
        }
        // The untap-step restriction (CR 502.3): "Enchanted creature doesn't
        // untap during its controller's untap step", "Lands don't untap
        // during their controllers' untap steps".
        crate::effect::Restriction::Untap(filter) => {
            let description = filter.description();
            if ["enchanted ", "equipped ", "fortified ", "this ", "that ", "the ", "target "]
                .iter()
                .any(|prefix| description.starts_with(prefix))
            {
                format!("{description} doesn't untap during its controller's untap step")
            } else if ironsmith_core::semantic_audit::semantic_audit_active()
                && (filter.has_non_mana_activated_ability
                    || (filter.with_counter.is_some()
                        && !filter.union_surface.counter_requirement_surface().2))
            {
                // A set read one object at a time ("with an hourglass counter
                // on it", "with an activated ability that isn't a mana
                // ability") is Oracle's "Each permanent ... doesn't untap
                // during its controller's untap step" (Temporal Distortion,
                // Tsabo's Web).
                format!(
                    "Each {} doesn't untap during its controller's untap step",
                    strip_indefinite_article(&description)
                )
            } else {
                format!(
                    "{} don't untap during their controllers' untap steps",
                    pluralize_relative_object_phrase(strip_indefinite_article(&description))
                )
            }
        }
        crate::effect::Restriction::ObjectRule { objects, rule } => {
            capitalize_first(&rule.describe(objects))
        }
        crate::effect::Restriction::BecomeUntapped(filter) => {
            let subject =
                declared_tag_backref_subject(filter).unwrap_or_else(|| filter.description());
            format!("{subject} can't become untapped")
        }
        crate::effect::Restriction::GainControl(filter, player) => {
            format!("{} can’t gain control of {}", player.description(), filter.description())
        }
        crate::effect::Restriction::BeAttachedByNew(hosts, attachments) => {
            format!("{}. This effect doesn’t remove attachments already attached to those permanents",
                describe_restriction(&crate::effect::Restriction::BeAttachedBy(hosts.clone(), attachments.clone())))
        }
        crate::effect::Restriction::BeAttachedBy(hosts, attachments) => {
            if attachments.subtypes.contains(&crate::types::Subtype::Equipment) {
                format!("{} can't be equipped", hosts.description())
            } else if attachments.other {
                format!("{} can't be enchanted by other Auras", hosts.description())
            } else {
                format!("{} can't be enchanted", hosts.description())
            }
        }
        crate::effect::Restriction::AttackBlockOrCrew(filter) => {
            format!("{} can't attack, block, or crew Vehicles", filter.description())
        }
        crate::effect::Restriction::BeBlocked(filter) => {
            let subject =
                restriction_backref_subject(filter).unwrap_or_else(|| filter.description());
            format!("{subject} can't be blocked")
        }
        crate::effect::Restriction::BeDestroyed(filter) => {
            let subject =
                restriction_backref_subject(filter).unwrap_or_else(|| filter.description());
            format!("{subject} can't be destroyed")
        }
        crate::effect::Restriction::BeRegenerated(filter) => {
            let subject = restriction_backref_subject(filter)
                .or_else(|| {
                    describe_prior_effect_tagged_filter_surface(filter)
                        .map(|s| capitalize_first(&s))
                })
                .unwrap_or_else(|| filter.description());
            format!("{subject} can't be regenerated")
        }
        crate::effect::Restriction::DiscardByCause { player, cause } => {
            if *player == crate::target::PlayerFilter::You
                && cause.controller_filter == Some(ironsmith_core::ControllerFilter::Opponent)
            {
                "Spells and abilities your opponents control can't cause you to discard cards"
                    .to_string()
            } else {
                format!(
                    "{} can't be caused to discard cards by causes matching {cause:?}",
                    describe_player_set_filter(player)
                )
            }
        }
        crate::effect::Restriction::BeSacrificedByCause { filter, cause }
            if cause.ability_kind.is_some() =>
        {
            describe_ability_kind_cause_protection(filter, cause, "sacrifice")
        }
        crate::effect::Restriction::BeExiledByCause { filter, cause } => {
            describe_ability_kind_cause_protection(filter, cause, "exile")
        }
        crate::effect::Restriction::BeSacrificedByCause { filter, cause } => {
            let opponent_effects_and_payments = cause.source_filter.is_none()
                && cause.controller_filter == Some(ironsmith_core::ControllerFilter::Opponent)
                && matches!(&cause.cause_type, Some(ironsmith_core::CauseTypeFilter::OneOf(types))
                    if types.len() == 2
                        && types.contains(&ironsmith_core::CauseType::Effect)
                        && types.contains(&ironsmith_core::CauseType::Cost));
            if opponent_effects_and_payments
                && filter
                    == &crate::target::ObjectFilter::permanent()
                        .controlled_by(crate::target::PlayerFilter::You)
            {
                "Spells and abilities your opponents control can't cause you to sacrifice permanents".to_string()
            } else {
                format!(
                    "{} can't be sacrificed by causes matching {cause:?}",
                    filter.description()
                )
            }
        }
        crate::effect::Restriction::MaximumBlockers { filter, maximum } => {
            format!(
                "{} can't be blocked by more than {} {}",
                filter.description(),
                if *maximum == 1 && ironsmith_core::semantic_audit::semantic_audit_active() {
                    "one".to_string()
                } else {
                    maximum.to_string()
                },
                if *maximum == 1 {
                    "creature"
                } else {
                    "creatures"
                }
            )
        }
        crate::effect::Restriction::BecomeSuspected(filter) => {
            format!("{} can't become suspected", filter.description())
        }
        // "You can't sacrifice those creatures": the referenced creatures can
        // only be sacrificed by their controller (the restricted player).
        crate::effect::Restriction::BeSacrificed(filter)
            if filter.tagged_constraints.len() == 1
                && filter.tagged_constraints.iter().all(|constraint| {
                    constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                })
                && !filter.tagged_constraints.iter().any(|constraint| {
                    matches!(constraint.tag.as_str(), "equipped" | "enchanted" | "fortified")
                })
                && filter.card_types.as_slice() == [CardType::Creature] =>
        {
            "You can't sacrifice those creatures".to_string()
        }
        // "Creatures you control but don't own ... can't be sacrificed"
        // (Garland, Royal Kidnapper): a controlled set reads in the plural.
        crate::effect::Restriction::BeSacrificed(filter)
            if filter.controller.is_some()
                && !filter.source
                && filter.tagged_constraints.is_empty()
                && filter.specific.is_none()
                && !filter.card_types.is_empty() =>
        {
            format!(
                "{} can't be sacrificed",
                pluralize_noun_phrase(filter.describe().without_article())
            )
        }
        crate::effect::Restriction::BeSacrificed(filter) => {
            format!("{} can't be sacrificed", filter.description())
        }
        crate::effect::Restriction::EnterBattlefield(filter) => {
            format!(
                "{} can't enter the battlefield",
                describe_zone_union_card_set(filter).unwrap_or_else(|| filter.description())
            )
        }
        crate::effect::Restriction::HaveCountersPlaced(filter) => {
            if ironsmith_core::semantic_audit::semantic_audit_active() {
                // "Counters can't be put on artifacts, creatures,
                // enchantments, or lands" (Solemnity): a bare union of card
                // types names each type in the plural.
                let mut bare_types = filter.clone();
                bare_types.card_types.clear();
                bare_types.zone = None;
                bare_types.union_surface = Default::default();
                if filter.card_types.len() >= 2
                    && matches!(filter.zone, None | Some(Zone::Battlefield))
                    && bare_types == ObjectFilter::default()
                {
                    let plural = filter
                        .card_types
                        .iter()
                        .map(|card_type| format!("{}s", card_type.name().to_ascii_lowercase()))
                        .collect::<Vec<_>>();
                    let list = match plural.as_slice() {
                        [first, second] => format!("{first} or {second}"),
                        [init @ .., last] => format!("{}, or {last}", init.join(", ")),
                        [] => String::new(),
                    };
                    return format!("counters can't be put on {list}");
                }
                let description = filter.description();
                // One definite permanent (the source, the attached object)
                // is the subject of its own rule: "Enchanted creature can't
                // have counters put on it."
                if filter.source
                    || filter.tagged_constraints.iter().any(|constraint| {
                        constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                    })
                {
                    return format!("{description} can't have counters put on it");
                }
                return format!("counters can't be put on {description}");
            }
            format!("counters can't be placed on {}", filter.description())
        }
        crate::effect::Restriction::HaveCounterTypePlaced(filter, counter_type) => {
            format!(
                "{} counters can't be put on {}",
                counter_type.description(),
                filter.description()
            )
        }
        crate::effect::Restriction::HaveCounterTypeRemoved(filter, counter_type) => {
            format!(
                "{} counters can't be removed from {}",
                counter_type.description(),
                filter.description()
            )
        }
        crate::effect::Restriction::DamageSourcesAreColorless(filter) => {
            let colors = filter
                .colors
                .map(|colors| {
                    crate::color::Color::ALL
                        .into_iter()
                        .filter(|color| colors.contains(*color))
                        .map(|color| color.name().to_ascii_lowercase())
                        .collect::<Vec<_>>()
                        .join(" and/or ")
                })
                .unwrap_or_default();
            if colors.is_empty() {
                "Permanents and spells are colorless sources of damage".to_string()
            } else {
                format!("{colors} permanents and spells are colorless sources of damage")
            }
        }
        crate::effect::Restriction::BeTargeted(filter) => {
            format!("{} can't be targeted", filter.description())
        }
        crate::effect::Restriction::BeTargetedFrom(filter, source_filter)
            if is_spells_or_activated_abilities_filter(source_filter) =>
        {
            let mut subject = filter.clone();
            subject.zone = None;
            format!(
                "{} can't be the targets of spells or activated abilities",
                pluralize_noun_phrase(subject.describe().without_article())
            )
        }
        crate::effect::Restriction::BeTargetedFrom(filter, source_filter) => {
            if let Some(source_description) = describe_spell_targeting_source_filter(source_filter)
            {
                return format!(
                    "{} can't be the target of {}",
                    filter.description(),
                    source_description
                );
            }
            // "spells or abilities your opponents control": only the
            // controller narrows the sources.
            let mut uncontrolled = source_filter.clone();
            let controller = uncontrolled.controller.take();
            // The stack-object scope is implied by "spells or abilities".
            if uncontrolled.zone == Some(Zone::Stack)
                && uncontrolled.stack_kind
                    == Some(crate::filter::StackObjectKind::SpellOrAbility)
            {
                uncontrolled.zone = None;
                uncontrolled.stack_kind = None;
            }
            if uncontrolled == crate::target::ObjectFilter::default()
                && let Some(controller) = controller
            {
                let who = match controller {
                    crate::target::PlayerFilter::Opponent => "your opponents".to_string(),
                    crate::target::PlayerFilter::You => "you".to_string(),
                    other => describe_player_filter(&other),
                };
                // "Creatures you control can't be the targets of ..."
                if filter.has_plural_object_noun_surface() {
                    let mut subject = filter.clone();
                    subject.zone = None;
                    return format!(
                        "{} can't be the targets of spells or abilities {who} control",
                        pluralize_noun_phrase(subject.describe().without_article())
                    );
                }
                return format!(
                    "{} can't be the target of spells or abilities {who} control",
                    filter.description()
                );
            }
            // A source filter scoped to spells or to abilities names that
            // kind alone: "can't be the target of Aura spells", "... of
            // abilities your opponents control", "... of abilities from
            // artifact sources".
            let mut scoped = source_filter.clone();
            let kind = scoped.stack_kind.take();
            if matches!(scoped.zone, Some(Zone::Stack)) {
                scoped.zone = None;
            }
            let (subject, target) = if filter.has_plural_object_noun_surface() {
                let mut subject = filter.clone();
                subject.zone = None;
                (pluralize_noun_phrase(subject.describe().without_article()), "targets")
            } else {
                (filter.description(), "target")
            };
            match kind {
                Some(crate::filter::StackObjectKind::Spell) => {
                    let spells = if scoped == crate::target::ObjectFilter::default() {
                        "spells".to_string()
                    } else {
                        format!("{} spells", describe_hexproof_from_filter(&scoped))
                    };
                    return format!("{subject} can't be the {target} of {spells}");
                }
                Some(crate::filter::StackObjectKind::Ability) => {
                    let controller = scoped.controller.take();
                    if scoped == crate::target::ObjectFilter::default() {
                        let who = match controller {
                            Some(crate::target::PlayerFilter::Opponent) => " your opponents control".to_string(),
                            Some(crate::target::PlayerFilter::You) => " you control".to_string(),
                            Some(other) => format!(" {} controls", describe_player_filter(&other)),
                            None => String::new(),
                        };
                        return format!("{subject} can't be the {target} of abilities{who}");
                    }
                    if controller.is_none() {
                        return format!(
                            "{subject} can't be the {target} of abilities from {} sources",
                            describe_hexproof_from_filter(&scoped)
                        );
                    }
                }
                _ => {}
            }
            let source_description = describe_hexproof_from_filter(source_filter);
            format!(
                "{} can't be the target of {} spells or abilities from {} sources",
                filter.description(),
                source_description,
                source_description
            )
        }
        crate::effect::Restriction::BeTargetedByRequirementsLimitedTo(filter, requirement_scope) => {
            // "can't be the target of spells or abilities that can target only Walls"
            let mut scope = requirement_scope.clone();
            scope.zone = None;
            let scope = pluralize_noun_phrase(scope.describe().without_article());
            format!(
                "{} can't be the target of spells or abilities that can target only {scope}",
                filter.description()
            )
        }
        crate::effect::Restriction::BeTargetedPlayer(filter) => {
            format!("{} can't be targeted", describe_player_set_filter(filter))
        }
        crate::effect::Restriction::BeTargetedPlayerFrom(player, source_filter)
            if is_spells_or_activated_abilities_filter(source_filter) =>
        {
            format!(
                "{} can't be the targets of spells or activated abilities",
                describe_player_set_filter(player)
            )
        }
        crate::effect::Restriction::BeTargetedPlayerFrom(player, source_filter) => {
            format!(
                "{} can't be the target of spells or abilities from {}",
                describe_player_set_filter(player),
                source_filter.description()
            )
        }
        crate::effect::Restriction::PlayerHexproofFrom(player, source_filter) => {
            if source_filter == &ObjectFilter::default() {
                return format!("{} have hexproof", describe_player_set_filter(player));
            }
            let source_description = describe_hexproof_from_filter(source_filter);
            format!(
                "{} have hexproof from {}",
                describe_player_set_filter(player),
                source_description
            )
        }
        crate::effect::Restriction::BeCounteredFrom(filter, sources) => {
            let sources = describe_spell_targeting_source_filter(sources).unwrap_or_else(|| sources.description());
            format!("{} can't be countered by {}", filter.description(), sources)
        }
        crate::effect::Restriction::BeCountered(filter) => {
            if let Some(spells) = describe_uncounterable_spells_subject(filter) {
                return format!("{spells} can't be countered");
            }
            format!("{} can't be countered", filter.description())
        }
        crate::effect::Restriction::TurnFaceUp(filter) => {
            format!("{} can't be turned face up", filter.description())
        }
        crate::effect::Restriction::Transform(filter) => {
            format!("{} can't transform", filter.description())
        }
        crate::effect::Restriction::PhaseOut(filter) => {
            format!("{} can't phase out", filter.description())
        }
        crate::effect::Restriction::PhaseIn(filter) => {
            let subject =
                declared_tag_backref_subject(filter).unwrap_or_else(|| filter.description());
            format!("{subject} can't phase in")
        }
        crate::effect::Restriction::AttackOrBlock(filter) => {
            // "Creatures that are enchanted can't attack or block" (Song of
            // Serenity): the authored postpositive attachment state.
            if filter.has_relative_attachment_state_surface()
                && let Some(attached) = filter.with_attached_object.as_deref()
                && !attached.source
                && attached.subtypes.as_slice() == [Subtype::Aura]
                && {
                    let mut bare = attached.clone();
                    bare.subtypes.clear();
                    bare == ObjectFilter::default()
                }
            {
                let mut host = filter.clone();
                host.with_attached_object = None;
                host.set_relative_attachment_state_surface(false);
                return format!(
                    "{} that are enchanted can't attack or block",
                    pluralize_noun_phrase(host.describe().without_article())
                );
            }
            // A generic attachment state ("creatures that are enchanted") is
            // a set of objects; only a source-anchored attachment is this
            // Aura's own host ("enchanted creature").
            if filter
                .with_attached_object
                .as_deref()
                .is_some_and(|attached| !attached.source)
            {
                return format!(
                    "{} can't attack or block",
                    pluralize_noun_phrase(filter.describe().without_article())
                );
            }
            let subject =
                declared_tag_backref_subject(filter).unwrap_or_else(|| filter.description());
            format!("{subject} can't attack or block")
        }
        crate::effect::Restriction::AttackOrBlockAlone(filter) => {
            format!("{} can't attack or block alone", filter.description())
        }
    }
}

/// The blockers an evasion still allows when the restricted blockers are
/// creatures narrowed only by exclusions: "creatures with flying or reach",
/// "artifact creatures and/or white creatures", "Walls".
fn describe_block_exception_allowed(blockers: &ObjectFilter) -> Option<String> {
    let mut rest = blockers.clone();
    if !matches!(rest.zone, None | Some(Zone::Battlefield))
        || !matches!(rest.card_types.as_slice(), [] | [CardType::Creature])
    {
        return None;
    }
    rest.zone = None;
    rest.card_types.clear();
    rest.union_surface = Default::default();
    let abilities = std::mem::take(&mut rest.excluded_static_abilities);
    let colors = std::mem::take(&mut rest.excluded_colors);
    let card_types = std::mem::take(&mut rest.excluded_card_types);
    let subtypes = std::mem::take(&mut rest.excluded_subtypes);
    if rest != ObjectFilter::default()
        || (abilities.is_empty() && colors.is_empty() && card_types.is_empty() && subtypes.is_empty())
    {
        return None;
    }
    // A subtype-only exception ("except by Krakens, Leviathans, Octopuses,
    // and Serpents") already reads through the audit's blocker-exception
    // surface, which lists the attackers the same way.
    if abilities.is_empty() && colors.is_empty() && card_types.is_empty() {
        return None;
    }
    let creature_noun = |filter: ObjectFilter| {
        let description = filter.description();
        pluralize_noun_phrase(strip_indefinite_article(description.trim()))
    };
    let mut allowed = Vec::new();
    for subtype in &subtypes {
        allowed.push(pluralize_noun_phrase(&subtype.to_string()));
    }
    for card_type in &card_types {
        allowed.push(creature_noun(ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
            card_types: vec![*card_type, CardType::Creature],
            ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::default())
        })));
    }
    for color in [
        crate::color::Color::White,
        crate::color::Color::Blue,
        crate::color::Color::Black,
        crate::color::Color::Red,
        crate::color::Color::Green,
    ] {
        if colors.contains(color) {
            allowed.push(creature_noun(ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                colors: Some(crate::color::ColorSet::from_color(color)),
                card_types: vec![CardType::Creature],
                ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::default())
            })));
        }
    }
    if !abilities.is_empty() {
        let mut labels = Vec::new();
        for ability in &abilities {
            // The qualifier a filter names the ability by ("creatures with
            // flying", "creatures with a morph ability").
            let label = ironsmith_core::filter_model::describe_filter_static_ability(*ability)?;
            labels.push(if *ability == crate::static_abilities::StaticAbilityId::Morph {
                format!("a {label} ability")
            } else {
                label.to_string()
            });
        }
        let labels = match labels.as_slice() {
            [only] => only.clone(),
            [first, second] => format!("{first} or {second}"),
            [leading @ .., last] => format!("{}, or {last}", leading.join(", ")),
            [] => return None,
        };
        allowed.push(format!("creatures with {labels}"));
    }
    Some(allowed.join(" and/or "))
}

/// "Human spells you control", "Spells with flash you cast": only spells can
/// be countered, so a subtype- or keyword-qualified stack filter reads as
/// those spells (CR 701.6a).
fn describe_uncounterable_spells_subject(filter: &ObjectFilter) -> Option<String> {
    if !matches!(filter.zone, None | Some(Zone::Stack))
        || !matches!(filter.stack_kind, None | Some(crate::filter::StackObjectKind::Spell))
    {
        return None;
    }
    let mut base = filter.clone();
    base.zone = None;
    base.stack_kind = None;
    // A spell filter's mana-cost marker and noun surface print nothing
    // ("Human spells you control": Goldbug).
    base.has_mana_cost = false;
    base.union_surface = Default::default();
    let tail = match (&base.controller, &base.cast_by) {
        (Some(PlayerFilter::You), None) => " you control",
        (None, Some(PlayerFilter::You)) => " you cast",
        (None, None) => "",
        _ => return None,
    };
    base.controller = None;
    base.cast_by = None;
    let with_flash =
        base.static_abilities == [crate::static_abilities::StaticAbilityId::Flash];
    if with_flash {
        base.static_abilities.clear();
    }
    let subtypes = std::mem::take(&mut base.subtypes);
    if base != ObjectFilter::default() || subtypes.len() > 1 || (subtypes.is_empty() && !with_flash) {
        return None;
    }
    let kind = subtypes.first().map(|subtype| format!("{subtype} ")).unwrap_or_default();
    let with = if with_flash { " with flash" } else { "" };
    Some(capitalize_first(&format!("{kind}spells{with}{tail}")))
}

/// "spells or activated abilities": a source union of exactly the spell and
/// activated-ability stack kinds with no other qualifier.
fn is_spells_or_activated_abilities_filter(source_filter: &ObjectFilter) -> bool {
    let [first, second] = source_filter.any_of.as_slice() else {
        return false;
    };
    let mut rest = source_filter.clone();
    rest.any_of.clear();
    let kind_only = |filter: &ObjectFilter, kind| {
        let mut bare = filter.clone();
        bare.stack_kind = None;
        filter.stack_kind == Some(kind) && bare == ObjectFilter::default()
    };
    rest == ObjectFilter::default()
        && ((kind_only(first, crate::filter::StackObjectKind::Spell)
            && kind_only(second, crate::filter::StackObjectKind::ActivatedAbility))
            || (kind_only(first, crate::filter::StackObjectKind::ActivatedAbility)
                && kind_only(second, crate::filter::StackObjectKind::Spell)))
}

pub(crate) fn describe_spell_targeting_source_filter(
    source_filter: &ObjectFilter,
) -> Option<String> {
    if source_filter.zone != Some(Zone::Stack)
        || source_filter.stack_kind != Some(StackObjectKind::Spell)
    {
        return None;
    }

    let mut rest = source_filter.clone();
    rest.zone = None;
    rest.stack_kind = None;
    // `has_mana_cost` marks the filter as naming spells (it is not matched
    // against objects), which the stack kind above already says.
    rest.has_mana_cost = false;
    if rest.subtypes == [crate::types::Subtype::Aura]
        && (rest.card_types.is_empty() || rest.card_types == [crate::types::CardType::Enchantment])
    {
        rest.subtypes.clear();
        rest.card_types.clear();
        if rest == ObjectFilter::default() {
            return Some("Aura spells".to_string());
        }
    }
    // An unqualified spell source is every spell ("can't be the targets of
    // spells": Dense Foliage, Lurker), not the filter's default noun.
    if rest == ObjectFilter::default() {
        return Some("spells".to_string());
    }

    // "red spells", "creature spells": a phrase its spell head closes.
    let phrase = source_filter.describe();
    (phrase.head_noun() == Some(ironsmith_core::filter_model::FilterHeadNoun::Spell)
        && phrase.indefinite_article().is_none()
        && phrase.before_head().is_some_and(|lead| !lead.is_empty())
        && phrase.after_head().is_some_and(str::is_empty))
    .then(|| phrase.plural())
    .flatten()
}

pub(crate) fn describe_hexproof_from_filter(filter: &ObjectFilter) -> String {
    // "hexproof from each of its colors" (Tam, Mindful First-Year).
    if let [constraint] = filter.tagged_constraints.as_slice()
        && constraint.tag.as_str() == ironsmith_core::tag::HEXPROOF_PROTECTED_OBJECT_TAG
        && constraint.relation == ironsmith_core::TaggedOpbjectRelation::SharesColorWithTagged
    {
        return "each of its colors".to_string();
    }
    if !filter.any_of.is_empty() {
        return filter
            .any_of
            .iter()
            .map(describe_hexproof_from_filter)
            .collect::<Vec<_>>()
            .join(" or ");
    }

    if is_exactly_all_magic_colors_filter(filter) {
        return "each color".to_string();
    }

    let description = filter.description();
    let fragment = description
        .strip_suffix(" permanent")
        .or_else(|| description.strip_suffix(" source"))
        .unwrap_or(description.as_str());
    // A bare type noun reads as a class: "hexproof from planeswalkers".
    if filter.card_types.len() == 1
        && filter.card_types[0]
            .to_string()
            .eq_ignore_ascii_case(fragment)
    {
        return format!("{fragment}s");
    }
    fragment.to_string()
}

pub(crate) fn is_exactly_all_magic_colors_filter(filter: &ObjectFilter) -> bool {
    let mut expected = ObjectFilter::default();
    expected.colors = Some(all_magic_colors());
    filter == &expected
}

pub(crate) fn all_magic_colors() -> crate::color::ColorSet {
    crate::color::ColorSet::WHITE
        .union(crate::color::ColorSet::BLUE)
        .union(crate::color::ColorSet::BLACK)
        .union(crate::color::ColorSet::RED)
        .union(crate::color::ColorSet::GREEN)
}

pub(crate) fn describe_sacrifice_cost_object_condition(
    _tag: &crate::tag::TagKey,
    filter: &ObjectFilter,
) -> Option<String> {
    if let Some(surface) = filter.additional_cost_object_surface() {
        let mut quality = filter.clone();
        quality.set_additional_cost_object_surface(None);
        quality.zone = None;
        let baseline_type = match surface.kind {
            crate::target::SacrificedObjectKind::Creature => Some(CardType::Creature),
            crate::target::SacrificedObjectKind::Artifact => Some(CardType::Artifact),
            crate::target::SacrificedObjectKind::Enchantment => Some(CardType::Enchantment),
            crate::target::SacrificedObjectKind::Permanent => None,
        };
        if let Some(baseline_type) = baseline_type {
            quality
                .card_types
                .retain(|card_type| *card_type != baseline_type);
        }
        let simple_subtype = (quality.subtypes.len() == 1).then(|| {
            let mut rest = quality.clone();
            rest.card_types.clear();
            rest.subtypes.clear();
            (rest == ObjectFilter::default()).then(|| quality.subtypes[0].to_string())
        });
        let simple_supertype = (quality.supertypes.len() == 1).then(|| {
            let mut rest = quality.clone();
            rest.supertypes.clear();
            (rest == ObjectFilter::default())
                .then(|| quality.supertypes[0].name().to_ascii_lowercase())
        });
        let simple_subtype = simple_subtype.flatten();
        let simple_supertype = simple_supertype.flatten();
        let simple_color = quality.colors.and_then(|colors| {
            let mut rest = quality.clone();
            rest.colors = None;
            (rest == ObjectFilter::default()).then(|| describe_token_color_words(colors, false))
        });
        let (mut description, needs_article) = if let Some(description) = simple_subtype {
            (description, true)
        } else if let Some(description) = simple_supertype.or(simple_color) {
            // Supertypes and colors are adjective predicates in Oracle:
            // "was legendary" / "was black", not "was a legendary".
            (description, false)
        } else {
            (
                quality.describe().without_article().to_string(),
                true,
            )
        };
        let mut needs_article = needs_article;
        for suffix in [" permanent", " card", " object"] {
            if let Some(stripped) = description.strip_suffix(suffix) {
                description = stripped.to_string();
                break;
            }
        }
        if description.is_empty() || description == "object" {
            return None;
        }
        // A bare state left over after the noun is stripped is an adjective
        // predicate in Oracle ("was tapped", not "was a tapped").
        if matches!(
            description.as_str(),
            "tapped" | "untapped" | "attacking" | "blocking" | "attacking or blocking"
        ) {
            needs_article = false;
        }
        let description = if needs_article {
            with_indefinite_article(&description)
        } else {
            description
        };
        return Some(format!("{} was {description}", surface.description()));
    }

    None
}

pub(crate) fn describe_comparison(cmp: &Comparison) -> String {
    match cmp {
        Comparison::GreaterThan(n) => format!("is greater than {n}"),
        Comparison::GreaterThanOrEqual(n) => format!("is at least {n}"),
        Comparison::Equal(n) => format!("is equal to {n}"),
        Comparison::LessThan(n) => format!("is less than {n}"),
        Comparison::LessThanOrEqual(n) => format!("is at most {n}"),
        Comparison::NotEqual(n) => format!("is not equal to {n}"),
        Comparison::OneOf(values) => format!(
            "is one of {}",
            values
                .iter()
                .map(i32::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Comparison::BetweenInclusive(min, max) => {
            format!("is between {min} and {max} inclusive")
        }
    }
}

pub(crate) fn basic_land_types_multiplier(value: &Value) -> Option<(&ObjectFilter, i32)> {
    match value.unhinted() {
        Value::BasicLandTypesAmong(filter) => Some((filter, 1)),
        Value::Scaled(value, factor) => {
            let (filter, mult) = basic_land_types_multiplier(value)?;
            Some((filter, mult * factor))
        }
        Value::Add(left, right) => {
            let (left_filter, left_mult) = basic_land_types_multiplier(left)?;
            let (right_filter, right_mult) = basic_land_types_multiplier(right)?;
            if left_filter == right_filter {
                Some((left_filter, left_mult + right_mult))
            } else {
                None
            }
        }
        _ => None,
    }
}

pub(crate) fn describe_basic_land_type_scope(filter: &ObjectFilter) -> String {
    let lands = describe_for_each_filter(filter);
    if lands == "land" {
        return "lands".to_string();
    }
    if let Some(rest) = lands.strip_prefix("land ") {
        return format!("lands {rest}");
    }
    lands
}

pub(crate) fn describe_basic_land_types_among(filter: &ObjectFilter) -> String {
    format!(
        "basic land types among {}",
        describe_basic_land_type_scope(filter)
    )
}

/// The singular counted unit: "+1/+1 for each basic land type among lands
/// you control" (Tromp the Domains).
pub(crate) fn describe_basic_land_type_among(filter: &ObjectFilter) -> String {
    format!(
        "basic land type among {}",
        describe_basic_land_type_scope(filter)
    )
}

pub(crate) fn describe_colors_that_sacrificed_object_was(filter: &ObjectFilter) -> Option<String> {
    if filter.card_types.len() != 1 {
        return None;
    }
    if !filter.tagged_constraints.iter().any(|constraint| {
        constraint.relation == TaggedOpbjectRelation::IsTaggedObject
            && constraint.tag.kind().is_result_of(crate::tag::TagRole::Sacrificed)
    }) {
        return None;
    }

    let mut rest = filter.clone();
    rest.card_types.clear();
    rest.tagged_constraints.clear();
    if rest.zone == Some(Zone::Battlefield) {
        rest.zone = None;
    }
    if rest != ObjectFilter::default() {
        return None;
    }

    Some(format!(
        "colors that {} was",
        describe_card_type_word_local(filter.card_types[0])
    ))
}

pub(crate) fn describe_colors_among(filter: &ObjectFilter) -> String {
    if let Some(text) = describe_colors_that_sacrificed_object_was(filter) {
        return text;
    }
    format!(
        "colors among {}",
        pluralize_noun_phrase(&describe_for_each_filter(filter))
    )
}

fn describe_prior_result_active_action(action: crate::effect::PriorEffectAction) -> &'static str {
    action.base_verb()
}

fn describe_prior_effect_result_surface(
    surface: &crate::effect::PriorEffectResultSurface,
) -> String {
    // The result of a hidden-zone action is a card ("If you reveal a land
    // card this way"); an untyped object filter over it never takes the
    // battlefield noun "permanent".
    if matches!(
        surface.action,
        crate::effect::PriorEffectAction::Discarded
            | crate::effect::PriorEffectAction::Drawn
            | crate::effect::PriorEffectAction::Milled
            | crate::effect::PriorEffectAction::Revealed
            | crate::effect::PriorEffectAction::Searched
    ) {
        return ironsmith_core::filter_model::with_untyped_filter_default_noun("card", || {
            describe_prior_effect_result_surface_inner(surface)
        });
    }
    describe_prior_effect_result_surface_inner(surface)
}

fn describe_prior_effect_result_surface_inner(
    surface: &crate::effect::PriorEffectResultSurface,
) -> String {
    if surface.action == crate::effect::PriorEffectAction::Copied
        && surface.actor == crate::effect::PriorEffectResultActor::You
        && surface.filter == ObjectFilter::default()
        && surface.quantifier == crate::effect::PriorEffectResultQuantifier::One
        && surface.required_count.is_none()
        && surface.shared_characteristic.is_none()
    {
        return if surface.negated { "you don't copy a spell this way" }
            else { "you copy a spell this way" }.to_string();
    }
    if surface.action == crate::effect::PriorEffectAction::PutIntoHand
        && surface.actor == crate::effect::PriorEffectResultActor::You
        && surface.filter == ObjectFilter::default()
        && surface.quantifier == crate::effect::PriorEffectResultQuantifier::One
        && surface.required_count.is_none()
        && surface.shared_characteristic.is_none()
    {
        return if surface.negated {
            "you didn't put a card into your hand this way"
        } else {
            "you put a card into your hand this way"
        }
        .to_string();
    }
    // A draw result counts cards, even without an object-type filter.
    if surface.action == crate::effect::PriorEffectAction::Drawn
        && surface.filter == ObjectFilter::default()
        && surface.quantifier == crate::effect::PriorEffectResultQuantifier::One
        && surface.required_count.is_none()
        && surface.shared_characteristic.is_none()
    {
        let phrase = match (surface.actor, surface.negated) {
            (crate::effect::PriorEffectResultActor::You, false) => "you draw a card",
            (crate::effect::PriorEffectResultActor::You, true) => "you don't draw a card",
            (crate::effect::PriorEffectResultActor::ThatPlayer, false) => {
                "that player draws a card"
            }
            (crate::effect::PriorEffectResultActor::ThatPlayer, true) => {
                "that player doesn't draw a card"
            }
            (crate::effect::PriorEffectResultActor::Passive, false) => "a card was drawn",
            (crate::effect::PriorEffectResultActor::Passive, true) => "no card was drawn",
            _ => "",
        };
        if !phrase.is_empty() {
            return format!("{phrase} this way");
        }
    }
    if surface.action == crate::effect::PriorEffectAction::Died {
        let mut filter = surface.filter.clone();
        filter.zone = None;
        filter.set_prior_effect_action_surface(None);
        let base = filter.describe().without_article()
            .trim()
            .to_string();
        let plural = surface.required_count.is_some()
            || surface.quantifier == crate::effect::PriorEffectResultQuantifier::OneOrMore;
        let mut object = if surface.negated {
            format!("no {}", pluralize_relative_object_phrase(&base))
        } else if let Some(count) = surface.required_count {
            let count = small_number_word(count).unwrap_or_else(|| count.to_string());
            format!("{count} {}", pluralize_relative_object_phrase(&base))
        } else if plural {
            format!("one or more {}", pluralize_relative_object_phrase(&base))
        } else {
            with_indefinite_article(&base)
        };
        if let Some(characteristic) = surface.shared_characteristic {
            object.push_str(&format!(" that share {}", characteristic.sharing_phrase()));
        }
        let verb = if plural || surface.negated {
            "die"
        } else {
            "dies"
        };
        return format!("{object} {verb} this way");
    }
    if surface.negated {
        let mut positive = surface.clone();
        positive.negated = false;
        if surface.actor == crate::effect::PriorEffectResultActor::Passive
            && surface.quantifier != crate::effect::PriorEffectResultQuantifier::ActionOnly
            && surface.required_count.is_none()
            && surface.shared_characteristic.is_none()
        {
            let mut filter = surface.filter.clone();
            filter.zone = None;
            filter.set_prior_effect_action_surface(None);
            let object =
                pluralize_relative_object_phrase(filter.describe().without_article());
            let action = if surface.put_into_exile_surface {
                "put into exile".to_string()
            } else {
                describe_prior_effect_action(surface.action).to_string()
            };
            return format!("no {object} were {action} this way");
        }
        // "If fewer than two cards were discarded this way": the negated
        // count threshold.
        if surface.actor == crate::effect::PriorEffectResultActor::Passive
            && surface.shared_characteristic.is_none()
            && !surface.put_into_exile_surface
            && let Some(required_count) = surface.required_count
            && required_count > 1
        {
            let mut filter = surface.filter.clone();
            filter.zone = None;
            filter.set_prior_effect_action_surface(None);
            let mut bare = filter.clone();
            bare.union_surface = Default::default();
            // An unqualified count of moved cards ("two cards were discarded").
            let object = if bare == ObjectFilter::default() {
                "cards".to_string()
            } else {
                pluralize_relative_object_phrase(filter.describe().without_article())
            };
            let count =
                small_number_word(required_count).unwrap_or_else(|| required_count.to_string());
            return format!(
                "fewer than {count} {object} were {} this way",
                describe_prior_effect_action(surface.action)
            );
        }
        // "If the player doesn't discard a card this way" (Chains of
        // Mephistopheles): a negated single-object result of a named actor.
        if surface.actor != crate::effect::PriorEffectResultActor::Passive
            && surface.quantifier == crate::effect::PriorEffectResultQuantifier::One
            && surface.required_count.is_none()
            && surface.shared_characteristic.is_none()
            && !surface.put_into_exile_surface
            && surface.action != crate::effect::PriorEffectAction::PutOntoBattlefield
        {
            let (actor, auxiliary) = match surface.actor {
                crate::effect::PriorEffectResultActor::You => ("you", "don't"),
                crate::effect::PriorEffectResultActor::ThatPlayer => (
                    if surface.definite_player_surface { "the player" } else { "that player" },
                    "doesn't",
                ),
                crate::effect::PriorEffectResultActor::It => ("it", "doesn't"),
                crate::effect::PriorEffectResultActor::Passive => ("the prior action", "doesn't"),
            };
            let mut filter = surface.filter.clone();
            filter.zone = None;
            filter.set_prior_effect_action_surface(None);
            let base = filter.describe().without_article().trim().to_string();
            return format!(
                "{actor} {auxiliary} {} {} this way",
                describe_prior_result_active_action(surface.action),
                with_indefinite_article(&base)
            );
        }
        return format!("not ({})", describe_prior_effect_result_surface(&positive));
    }
    if surface.action == crate::effect::PriorEffectAction::Returned
        && surface.actor == crate::effect::PriorEffectResultActor::Passive
        && surface.quantifier == crate::effect::PriorEffectResultQuantifier::One
        && surface.required_count.is_none()
        && surface.shared_characteristic.is_none()
        && let Some(antecedent) = surface.filter.demonstrative_antecedent_surface()
    {
        return format!(
            "{} is returned to its owner's hand this way",
            antecedent.phrase()
        );
    }
    if surface.quantifier == crate::effect::PriorEffectResultQuantifier::ActionOnly {
        return match (surface.actor, surface.action) {
            (
                crate::effect::PriorEffectResultActor::You,
                crate::effect::PriorEffectAction::Searched,
            ) => "you search your library this way".to_string(),
            (
                crate::effect::PriorEffectResultActor::It,
                crate::effect::PriorEffectAction::Connived,
            ) => "it connives this way".to_string(),
            (
                crate::effect::PriorEffectResultActor::Passive,
                crate::effect::PriorEffectAction::Prevented,
            ) => "damage is prevented this way".to_string(),
            (
                crate::effect::PriorEffectResultActor::Passive,
                crate::effect::PriorEffectAction::Removed,
            ) => "one or more counters are removed this way".to_string(),
            (
                crate::effect::PriorEffectResultActor::Passive,
                crate::effect::PriorEffectAction::CountersMoved(kind),
            ) => format!(
                "one or more {} counters are moved this way",
                kind.description()
            ),
            (
                crate::effect::PriorEffectResultActor::Passive,
                crate::effect::PriorEffectAction::Countered,
            ) => "an ability is countered this way".to_string(),
            (actor, action) => {
                let actor = match actor {
                    crate::effect::PriorEffectResultActor::Passive => "the prior action",
                    crate::effect::PriorEffectResultActor::You => "you",
                    crate::effect::PriorEffectResultActor::ThatPlayer => "that player",
                    crate::effect::PriorEffectResultActor::It => "it",
                };
                format!(
                    "{actor} {} this way",
                    describe_prior_result_active_action(action)
                )
            }
        };
    }
    let mut filter = surface.filter.clone();
    filter.zone = None;
    filter.tagged_constraints.retain(|constraint| {
        !(constraint.tag.as_str() == "__it__"
            && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject)
    });
    filter.set_prior_effect_action_surface(None);
    // "If that spell's mana value was 2 or less" (Reject Imperfection): the
    // one countered spell gated only on a mana-value bound.
    if surface.action == crate::effect::PriorEffectAction::Countered
        && surface.actor == crate::effect::PriorEffectResultActor::Passive
        && surface.quantifier == crate::effect::PriorEffectResultQuantifier::One
        && surface.required_count.is_none()
        && let Some(crate::filter::Comparison::LessThanOrEqual(bound)) = filter.mana_value
    {
        let mut unbounded = filter.clone();
        unbounded.mana_value = None;
        unbounded.stack_kind = None;
        if unbounded == ObjectFilter::default() {
            return format!("that spell's mana value was {bound} or less");
        }
    }
    // "Counter target spell. If that spell is countered this way, ..." (Fold
    // into Aether): an unqualified countered object is the countered spell,
    // never "a permanent" (a permanent is never itself countered).
    if surface.action == crate::effect::PriorEffectAction::Countered
        && surface.actor == crate::effect::PriorEffectResultActor::Passive
        && surface.quantifier == crate::effect::PriorEffectResultQuantifier::One
        && surface.required_count.is_none()
    {
        let mut unqualified = filter.clone();
        if unqualified.stack_kind == Some(crate::filter::StackObjectKind::Spell) {
            unqualified.stack_kind = None;
        }
        // The countered-object window carries the spell's "has a mana cost"
        // quality from the counter target; it is not a qualifier.
        unqualified.has_mana_cost = false;
        if unqualified == ObjectFilter::default() {
            return "that spell is countered this way".to_string();
        }
    }
    // Casting describes a spell on the stack, including typed spells.
    if surface.action == crate::effect::PriorEffectAction::Cast {
        filter.stack_kind = Some(crate::filter::StackObjectKind::Spell);
        filter.zone = Some(Zone::Stack);
    }
    let base = if filter.stack_kind == Some(crate::filter::StackObjectKind::Spell)
        && filter.zone.is_none()
        && filter.card_types.is_empty()
        && filter.all_card_types.is_empty()
        && filter.excluded_card_types.is_empty()
    {
        "spell".to_string()
    } else {
        filter.describe().without_article()
            .trim()
            .to_string()
    };
    if let Some(required_count) = surface.required_count {
        let count = small_number_word(required_count).unwrap_or_else(|| required_count.to_string());
        let mut object = format!(
            "{count} {}",
            pluralize_relative_object_phrase(base.as_str())
        );
        if let Some(characteristic) = surface.shared_characteristic {
            object.push_str(&format!(" that share {}", characteristic.sharing_phrase()));
        }
        if surface.actor != crate::effect::PriorEffectResultActor::Passive {
            let actor = match surface.actor {
                crate::effect::PriorEffectResultActor::You => "you",
                crate::effect::PriorEffectResultActor::ThatPlayer => "that player",
                crate::effect::PriorEffectResultActor::It => "it",
                crate::effect::PriorEffectResultActor::Passive => unreachable!(),
            };
            return format!(
                "{actor} {} {object} this way",
                describe_prior_result_active_action(surface.action)
            );
        }
        let copula = if surface.action == crate::effect::PriorEffectAction::PutOntoBattlefield {
            "are"
        } else {
            "were"
        };
        return format!(
            "{object} {copula} {} this way",
            describe_prior_effect_action(surface.action)
        );
    }
    let object = match surface.quantifier {
        crate::effect::PriorEffectResultQuantifier::One => with_indefinite_article(&base),
        crate::effect::PriorEffectResultQuantifier::OneOrMore => {
            format!("one or more {}", pluralize_relative_object_phrase(&base))
        }
        crate::effect::PriorEffectResultQuantifier::ActionOnly => String::new(),
    };
    let actor = match surface.actor {
        crate::effect::PriorEffectResultActor::Passive => None,
        crate::effect::PriorEffectResultActor::You => Some("you"),
        crate::effect::PriorEffectResultActor::ThatPlayer => Some(if surface.definite_player_surface {
            "the player"
        } else {
            "that player"
        }),
        crate::effect::PriorEffectResultActor::It => Some("it"),
    };
    if let Some(actor) = actor {
        let action = describe_prior_result_active_action(surface.action);
        if object.is_empty() {
            let phrase = format!("{action} this way");
            let phrase = if actor == "you" { phrase } else { normalize_third_person_verb_phrase(&phrase) };
            return format!("{actor} {phrase}");
        }
        // "When you put one or more Equipment onto the battlefield this
        // way" (Gilgamesh): the object sits between the verb and its
        // destination.
        if surface.action == crate::effect::PriorEffectAction::PutOntoBattlefield {
            return format!("{actor} put {object} onto the battlefield this way");
        }
        let phrase = format!("{action} {object} this way");
        let phrase = if actor == "you" { phrase } else { normalize_third_person_verb_phrase(&phrase) };
        return format!("{actor} {phrase}");
    }

    if surface.put_into_exile_surface && surface.action == crate::effect::PriorEffectAction::Exiled
    {
        let verb = if surface.quantifier == crate::effect::PriorEffectResultQuantifier::OneOrMore {
            "are"
        } else {
            "is"
        };
        return format!("{object} {verb} put into exile this way");
    }
    let copula = match (
        surface.action,
        surface.quantifier == crate::effect::PriorEffectResultQuantifier::OneOrMore,
    ) {
        // Damage results are stated in the present: "If a Werewolf is dealt
        // damage this way".
        (
            crate::effect::PriorEffectAction::PutOntoBattlefield
            | crate::effect::PriorEffectAction::PutIntoGraveyard
            | crate::effect::PriorEffectAction::DealtDamage,
            false,
        ) => "is",
        (
            crate::effect::PriorEffectAction::PutOntoBattlefield
            | crate::effect::PriorEffectAction::PutIntoGraveyard
            | crate::effect::PriorEffectAction::DealtDamage,
            true,
        ) => "are",
        (_, false) => "was",
        (_, true) => "were",
    };
    format!(
        "{object} {copula} {} this way",
        describe_prior_effect_action(surface.action)
    )
}

pub(crate) fn describe_effect_predicate(predicate: &EffectPredicate) -> String {
    match predicate {
        EffectPredicate::NamedActionCompleted {label}=>format!("the preceding program included the {label} action"),
        EffectPredicate::ResultObjectsMatch {filter,negated} => format!("you {}create {} this way",if *negated {"don't "}else{""},filter.description()),
        EffectPredicate::Succeeded => "succeeded".to_string(),
        EffectPredicate::Failed => "failed".to_string(),
        EffectPredicate::Happened => "happened".to_string(),
        EffectPredicate::DidNotHappen => "that doesn't happen".to_string(),
        EffectPredicate::SearchedLibrary => "you search your library this way".to_string(),
        EffectPredicate::HappenedNotReplaced => "happened and was not replaced".to_string(),
        EffectPredicate::ExcessDamageDealt => "excess damage was dealt this way".to_string(),
        EffectPredicate::ExcessDamageDealtToCreature => {
            "excess damage was dealt to a creature this way".to_string()
        }
        EffectPredicate::ExcessDamageDealtToObjectMatching(filter) => {
            format!("excess damage was dealt to {} this way", filter.description())
        }
        EffectPredicate::DealtDamageToPlayer => "a player is dealt damage this way".to_string(),
        EffectPredicate::ExcessDamageRedirected => {
            "excess damage would be dealt to that creature this way".to_string()
        }
        EffectPredicate::AffectedObjectMatchesCardType { card_type, negated } => {
            let relation = if *negated { "isn't" } else { "is" };
            format!(
                "the affected object {relation} {}",
                card_type.name().to_ascii_lowercase()
            )
        }
        EffectPredicate::PlayerActionObjectHasGreatestManaValue { player, action } => format!(
            "{} {} an object tied for greatest mana value among those objects",
            describe_player_filter(player), describe_prior_effect_action(*action)
        ),
        EffectPredicate::PlayerAffectedObjectHasGreatestManaValue { player } => format!(
            "{} affected an object tied for greatest mana value",
            describe_player_filter(player)
        ),
        EffectPredicate::AffectedObjectsShare { required_count, characteristic } => {
            let shared = match characteristic {
                crate::ObjectCharacteristic::Name => "have the same name".to_string(),
                crate::ObjectCharacteristic::Color => "share a color".to_string(),
                crate::ObjectCharacteristic::CardType => "share a card type".to_string(),
                crate::ObjectCharacteristic::AllCardTypes => {
                    "share all their card types".to_string()
                }
                crate::ObjectCharacteristic::PermanentType => "share a permanent type".to_string(),
                crate::ObjectCharacteristic::ManaValue => "have the same mana value".to_string(),
                crate::ObjectCharacteristic::Subtype(family) => format!("share a {} type", match family {
                    crate::types::SubtypeFamily::Creature => "creature",
                    crate::types::SubtypeFamily::Land => "land",
                    _ => "subtype",
                }),
            };
            format!("{} or more of those cards {shared}", small_number_word(*required_count)
                .unwrap_or_else(|| required_count.to_string()))
        }
        EffectPredicate::PriorEffectResult(surface) => {
            describe_prior_effect_result_surface(surface)
        }
        EffectPredicate::Value(cmp) => format!("its count {}", describe_comparison(cmp)),
        EffectPredicate::Chosen => "was chosen".to_string(),
        EffectPredicate::WasDeclined => "was declined".to_string(),
        EffectPredicate::ChoiceUnavailable => "no choice was available this way".to_string(),
    }
}

/// "each creature they control attacks that player": what a must-attack
/// requirement demands, before the "if able" that closes it.
pub(crate) fn describe_must_attack_player_requirement(
    attackers: &ObjectFilter,
    player: &PlayerFilter,
) -> String {
    // A requirement over a live filter binds every matching creature
    // ("each creature they control attacks ...", The Brothers' War),
    // not one creature.
    let subject = restriction_backref_subject(attackers).unwrap_or_else(|| {
        let description = attackers.description();
        if attackers.tagged_constraints.is_empty()
            && !attackers.source
            && attackers.controller.is_some()
        {
            format!("each {}", strip_indefinite_article(&description))
        } else {
            description
        }
    });
    format!("{subject} attacks {}", describe_player_filter(player))
}

pub(crate) fn tag_action_from_name(tag: &TagKey) -> Option<&'static str> {
    use crate::tag::TagRole;
    let kind = tag.kind();
    // The completed original action of a sacrifice cost.
    if kind.is_original_of(TagRole::SacrificeCost) {
        return Some("sacrificed");
    }
    [
        (TagRole::Sacrifice, "sacrificed"),
        (TagRole::Sacrificed, "sacrificed"),
        (TagRole::Destroyed, "destroyed"),
        (TagRole::Damaged, "dealt damage"),
        (TagRole::Counters, "that had counters put on them"),
        (TagRole::Exiled, "exiled"),
        (TagRole::Discarded, "discarded"),
        (TagRole::Revealed, "revealed"),
        (TagRole::Returned, "returned"),
        (TagRole::Countered, "countered"),
        (TagRole::Died, "died"),
        (TagRole::Milled, "milled"),
        (TagRole::Goaded, "goaded"),
        (TagRole::Phased, "that phased out"),
        (TagRole::Prevented, "prevented"),
        (TagRole::Shuffled, "shuffled"),
        (TagRole::Tapped, "tapped"),
        (TagRole::Moved, "put"),
    ]
    .into_iter()
    .find_map(|(role, action)| kind.is_named(role).then_some(action))
}

pub(crate) fn this_way_action_from_tag(tag: &TagKey) -> Option<&'static str> {
    if tag.as_str() == crate::effects::REVEALED_THIS_WAY_TAG
        || tag.as_str() == crate::effects::PUBLIC_REVEALED_TAG
    {
        return Some("revealed");
    }
    if let Some(action) = tag_action_from_name(tag) {
        return Some(action);
    }
    for (helper_action, rendered) in [
        ("revealed", "revealed"),
        ("destroyed", "destroyed"),
        ("exiled", "exiled"),
        ("discarded", "discarded"),
        ("sacrificed", "sacrificed"),
        ("milled", "milled"),
        ("returned", "returned"),
        ("countered", "countered"),
        ("died", "died"),
    ] {
        if crate::cards::is_sentence_helper_tag(tag.as_str(), helper_action) {
            return Some(rendered);
        }
    }
    None
}

pub(crate) fn describe_permanent_card_filter_surface(filter: &ObjectFilter) -> Option<String> {
    const PERMANENT_TYPES: [CardType; 6] = [
        CardType::Artifact,
        CardType::Creature,
        CardType::Enchantment,
        CardType::Land,
        CardType::Planeswalker,
        CardType::Battle,
    ];
    if filter.card_types.len() != PERMANENT_TYPES.len()
        || !PERMANENT_TYPES
            .iter()
            .all(|card_type| filter.card_types.contains(card_type))
    {
        return None;
    }

    let mut remainder = filter.clone();
    remainder.card_types.clear();
    if remainder.zone == Some(Zone::Battlefield) {
        remainder.zone = None;
    }
    let subtypes = std::mem::take(&mut remainder.subtypes);
    let mana_value = remainder.mana_value.take();
    remainder.set_explicit_card_noun(false);
    if remainder != ObjectFilter::default() {
        return None;
    }

    let mut description = if subtypes.is_empty() {
        "a permanent card".to_string()
    } else {
        let subtype_text =
            join_with_and(&subtypes.iter().map(ToString::to_string).collect::<Vec<_>>());
        with_indefinite_article(&format!("{subtype_text} permanent card"))
    };
    if let Some(mana_value) = mana_value {
        let comparison = describe_filter_comparison_tail(&mana_value);
        description.push_str(&format!(" with mana value {comparison}"));
    }
    Some(description)
}

pub(crate) fn describe_player_tagged_object_text(tag: &TagKey, filter: &ObjectFilter) -> String {
    let action = this_way_action_from_tag(tag);
    let card_context = matches!(action, Some("revealed" | "milled" | "discarded"))
        // A type exclusion such as "noncreature card" is broader than a
        // noncreature permanent. Preserve that card-set surface when the
        // remembered result is in exile.
        || (action == Some("exiled")
            && !filter.excluded_card_types.is_empty());
    if card_context
        && !filter.card_types.is_empty()
        && filter.zone.is_none()
        && filter.controller.is_none()
        && filter.owner.is_none()
        && filter.subtypes.is_empty()
        && filter.any_of.is_empty()
        && filter.tagged_constraints.is_empty()
    {
        if let Some(permanent) = describe_permanent_card_filter_surface(filter) {
            return permanent;
        }
        let words = filter
            .card_types
            .iter()
            .map(|card_type| describe_card_type_word_local(*card_type).to_string())
            .collect::<Vec<_>>();
        let type_phrase = join_with_or(&words);
        let described_type = with_indefinite_article(&type_phrase);
        let desc = filter.describe();
        let bare_desc = desc.without_article();
        let bare_type = strip_leading_article(&described_type);
        if let Some(rest) = bare_desc.strip_prefix(bare_type) {
            if filter.has_explicit_card_noun() {
                return format!("{described_type}{rest}");
            }
            return format!("{described_type} card{rest}");
        }
        return with_indefinite_article(&format!("{type_phrase} card"));
    }
    if card_context
        && filter.card_types.is_empty()
        && filter.excluded_card_types.len() == 1
        && filter.zone.is_none()
        && filter.controller.is_none()
        && filter.owner.is_none()
        && filter.subtypes.is_empty()
        && filter.any_of.is_empty()
        && filter.tagged_constraints.is_empty()
        && filter.mana_value.is_none()
    {
        let excluded = describe_card_type_word_local(filter.excluded_card_types[0]);
        return with_indefinite_article(&format!("non{excluded} card"));
    }

    // A revealed/milled/discarded result is a card: an untyped filter over it
    // ("a card with three or more colored mana symbols") takes the card noun.
    let desc = if card_context && filter.zone.is_none() {
        filter.description_with_default_noun("card")
    } else {
        filter.description()
    };
    let stripped = strip_leading_article(&desc).to_ascii_lowercase();
    if card_context && stripped == "land" {
        return "a land card".to_string();
    }
    if card_context && stripped == "creature" {
        return "a creature card".to_string();
    }
    if filter.subtypes.len() == 1
        && filter.card_types.is_empty()
        && filter.all_card_types.is_empty()
        && filter.any_of.is_empty()
        && filter.tagged_constraints.is_empty()
    {
        match filter.subtypes[0] {
            Subtype::Equipment => return "an Equipment".to_string(),
            Subtype::Aura => return "an Aura".to_string(),
            _ => {}
        }
    }
    with_indefinite_article(&desc)
}

pub(crate) fn is_owned_player_zone(zone: Option<Zone>) -> bool {
    matches!(
        zone,
        Some(Zone::Graveyard | Zone::Hand | Zone::Library | Zone::Command)
    )
}

pub(crate) fn describe_owned_player_zone_filter(
    player: &PlayerFilter,
    filter: &ObjectFilter,
) -> String {
    let mut described = filter.clone();
    if described.owner.is_none() {
        described.owner = Some(player.clone());
    }
    described.description()
}

pub(crate) fn describe_player_relative_condition(condition: &Condition) -> Option<String> {
    match condition {
        Condition::PlayerTappedLandForManaThisTurn { player } => {
            if *player != PlayerFilter::IteratedPlayer {
                return None;
            }
            Some("tapped a land for mana this turn".to_string())
        }
        Condition::PlayerHadLandEnterBattlefieldThisTurn { player } => {
            if *player != PlayerFilter::IteratedPlayer {
                return None;
            }
            Some("had a land enter the battlefield under their control this turn".to_string())
        }
        Condition::PlayerDescendedThisTurn { player } => {
            if *player != PlayerFilter::IteratedPlayer {
                return None;
            }
            Some("descended this turn".to_string())
        }
        Condition::ValueComparison {
            left: Value::MaxCardsDrawnThisTurn(PlayerFilter::IteratedPlayer),
            operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
            right: Value::Fixed(count),
        } => {
            let count_text = small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
            Some(format!("drew {count_text} or more cards this turn"))
        }
        Condition::ValueComparison {
            left: Value::LandsEnteredBattlefieldThisTurn(PlayerFilter::IteratedPlayer),
            operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
            right: Value::Fixed(count),
        } => {
            let count_text = small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
            Some(format!(
                "had {count_text} or more lands enter the battlefield under their control this turn"
            ))
        }
        Condition::ValueComparison {
            left: Value::Count(controlled),
            operator,
            right: Value::Fixed(count),
        } if controlled.controller == Some(PlayerFilter::IteratedPlayer)
            && controlled.zone.is_none_or(|zone| zone == Zone::Battlefield) =>
        {
            let mut object_filter = controlled.clone();
            object_filter.controller = None;
            object_filter.zone = None;
            let objects = pluralize_relative_object_phrase(strip_indefinite_article(
                &object_filter.description(),
            ));
            let count_text = small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
            let threshold = match operator {
                crate::effect::ValueComparisonOperator::GreaterThan => {
                    format!("more than {count_text}")
                }
                crate::effect::ValueComparisonOperator::GreaterThanOrEqual => {
                    format!("{count_text} or more")
                }
                crate::effect::ValueComparisonOperator::Equal => {
                    format!("exactly {count_text}")
                }
                crate::effect::ValueComparisonOperator::LessThan => {
                    format!("fewer than {count_text}")
                }
                crate::effect::ValueComparisonOperator::LessThanOrEqual => {
                    format!("{count_text} or fewer")
                }
                crate::effect::ValueComparisonOperator::NotEqual => return None,
            };
            Some(format!("controls {threshold} {objects}"))
        }
        Condition::ValueComparison {
            left: Value::Count(controlled),
            operator: crate::effect::ValueComparisonOperator::LessThan,
            right: Value::Count(yours),
        } if controlled.controller == Some(PlayerFilter::IteratedPlayer)
            && yours.controller == Some(PlayerFilter::You) =>
        {
            let mut controlled_base = controlled.clone();
            controlled_base.controller = None;
            let mut your_base = yours.clone();
            your_base.controller = None;
            (controlled_base == your_base).then(|| {
                let objects = pluralize_relative_object_phrase(strip_indefinite_article(
                    &controlled_base.description(),
                ));
                format!("controls fewer {objects} than you")
            })
        }
        Condition::PlayerTaggedObjectMatches {
            player,
            tag,
            filter,
            mode,
        } => {
            if *player != PlayerFilter::IteratedPlayer
                || *mode != crate::effect::TaggedObjectMatchMode::CurrentOrLastKnown
            {
                return None;
            }
            let action = tag_action_from_name(tag)?;
            // "Each player who discarded a card with the greatest mana value
            // among cards discarded this way" (Scythe Specter): the maximum is
            // taken over the same tagged set the player's own card belongs to.
            if let Some(crate::filter::Comparison::EqualExpr(value)) = &filter.mana_value
                && let Value::GreatestManaValue(among) = value.as_ref()
                && *among == ObjectFilter::tagged(tag.clone())
            {
                let mut rest = filter.clone();
                rest.mana_value = None;
                rest.union_surface = Default::default();
                if rest == ObjectFilter::default() {
                    return Some(format!(
                        "{action} a card with the greatest mana value among cards {action} this way"
                    ));
                }
            }
            let object_text = with_indefinite_article(&filter.description());
            Some(format!("{action} {object_text} this way"))
        }
        Condition::PlayerTaggedObjectEnteredBattlefieldThisTurn { player, tag } => {
            if *player != PlayerFilter::IteratedPlayer {
                return None;
            }
            let action = tag_action_from_name(tag)?;
            Some(format!("{action} it this way"))
        }
        Condition::SourceIsInZone(zone) => Some(match zone {
            Zone::Hand => "this card is in your hand".to_string(),
            Zone::Graveyard => "this card is in your graveyard".to_string(),
            Zone::Library => "this card is in your library".to_string(),
            Zone::Exile => "this card is exiled".to_string(),
            Zone::Command => "this card is in the command zone".to_string(),
            _ => return None,
        }),
        _ => None,
    }
}

pub(crate) fn spell_cast_this_turn_condition_filter(
    condition: &Condition,
) -> Option<(&PlayerFilter, &ObjectFilter)> {
    let Condition::ValueComparison {
        left:
            Value::SpellsCastThisTurnMatching {
                player,
                filter,
                exclude_source: false,
            },
        operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
        right: Value::Fixed(1),
    } = condition
    else {
        return None;
    };
    Some((player, filter))
}

pub(crate) fn describe_spell_cast_condition_object(filter: &ObjectFilter) -> String {
    let described = describe_for_each_filter(filter);
    if filter.stack_kind == Some(crate::filter::StackObjectKind::Spell)
        && matches!(described.as_str(), "object" | "permanent" | "card")
    {
        return "a spell".to_string();
    }
    if described == "card in your hand" || described == "spell in your hand" {
        return "a spell from your hand".to_string();
    }
    with_indefinite_article(&described)
}

pub(crate) fn describe_both_spell_cast_condition(
    left: &Condition,
    right: &Condition,
) -> Option<String> {
    let (left_player, left_filter) = spell_cast_this_turn_condition_filter(left)?;
    let (right_player, right_filter) = spell_cast_this_turn_condition_filter(right)?;
    if left_player != right_player {
        return None;
    }
    let left_spell = describe_spell_cast_condition_object(left_filter);
    let right_spell = describe_spell_cast_condition_object(right_filter);
    let opener = match left_player {
        PlayerFilter::You => "you've cast".to_string(),
        player => {
            let subject = describe_player_filter(player);
            format!("{} {} cast", subject, player_verb(&subject, "have", "has"))
        }
    };
    Some(format!(
        "{opener} both {left_spell} and {right_spell} this turn"
    ))
}

pub(crate) fn describe_missing_counter_spell_cast_gate(
    left: &Condition,
    right: &Condition,
) -> Option<String> {
    describe_missing_counter_spell_cast_gate_ordered(left, right)
        .or_else(|| describe_missing_counter_spell_cast_gate_ordered(right, left))
}

pub(crate) fn describe_missing_counter_spell_cast_gate_ordered(
    spell_condition: &Condition,
    counter_condition: &Condition,
) -> Option<String> {
    let Condition::SourceHasNoCounter(counter_type) = counter_condition else {
        return None;
    };
    let Condition::Not(inner) = spell_condition else {
        return None;
    };
    if !matches!(
        inner.as_ref(),
        Condition::ValueComparison {
            left: Value::SpellsCastThisTurnMatching {
                exclude_source: false,
                ..
            },
            operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
            right: Value::Fixed(1),
        }
    ) {
        return None;
    }
    Some(format!(
        "{} and this creature doesn't have {} on it",
        describe_condition(spell_condition),
        with_indefinite_article(&format!("{} counter", counter_type.description()))
    ))
}

pub(crate) fn happily_permanents_you_control_filter() -> ObjectFilter {
    ObjectFilter::permanent().you_control()
}

pub(crate) fn happily_cards_in_your_graveyard_filter() -> ObjectFilter {
    ObjectFilter::default()
        .in_zone(Zone::Graveyard)
        .owned_by(PlayerFilter::You)
}

pub(crate) fn happily_card_type_scope_filter() -> ObjectFilter {
    let mut filter = ObjectFilter::default();
    filter.any_of = vec![
        happily_permanents_you_control_filter(),
        happily_cards_in_your_graveyard_filter(),
    ];
    filter
}

pub(crate) fn describe_happily_scope(filter: &ObjectFilter) -> Option<&'static str> {
    if *filter == happily_permanents_you_control_filter() {
        return Some("permanents you control");
    }
    if *filter == happily_card_type_scope_filter() {
        return Some("permanents you control and/or cards in your graveyard");
    }
    None
}

pub(crate) fn describe_happily_value_comparison(
    left: &Value,
    operator: crate::effect::ValueComparisonOperator,
    right: &Value,
) -> Option<String> {
    match (left, operator, right) {
        (
            Value::ColorsAmong(filter),
            crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
            Value::Fixed(count),
        ) if *count == 5 && *filter == happily_permanents_you_control_filter() => {
            Some("there are five colors among permanents you control".to_string())
        }
        (
            Value::CardTypesAmong(filter),
            crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
            Value::Fixed(count),
        ) => {
            let scope = describe_happily_scope(filter)?;
            let count_text = small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
            Some(format!(
                "there are {count_text} or more card types among {scope}"
            ))
        }
        (
            Value::LifeTotal(PlayerFilter::You),
            crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
            Value::StartingLifeTotal(PlayerFilter::You),
        ) => {
            Some("your life total is greater than or equal to your starting life total".to_string())
        }
        _ => None,
    }
}

pub(crate) fn collect_and_conditions<'a>(condition: &'a Condition, out: &mut Vec<&'a Condition>) {
    if let Condition::And(left, right) = condition {
        collect_and_conditions(left, out);
        collect_and_conditions(right, out);
    } else {
        out.push(condition);
    }
}

pub(crate) fn describe_happily_ever_after_condition(condition: &Condition) -> Option<String> {
    let mut conditions = Vec::new();
    collect_and_conditions(condition, &mut conditions);
    let [first, second, third] = conditions.as_slice() else {
        return None;
    };

    let first = match first {
        Condition::ValueComparison {
            left,
            operator,
            right,
        } => describe_happily_value_comparison(left, *operator, right)?,
        _ => return None,
    };
    let second = match second {
        Condition::ValueComparison {
            left,
            operator,
            right,
        } => describe_happily_value_comparison(left, *operator, right)?,
        _ => return None,
    };
    let third = match third {
        Condition::ValueComparison {
            left,
            operator,
            right,
        } => describe_happily_value_comparison(left, *operator, right)?,
        _ => return None,
    };

    Some(format!("{first}, {second}, and {third}"))
}

pub(crate) fn pluralize_relative_object_phrase(phrase: &str) -> String {
    let mut plural = if let Some((head, tail)) = phrase.split_once(" attached to ") {
        // Attachment provenance is postpositive. Pluralize the selected
        // object's noun rather than the object serving as its attachment
        // anchor ("Aura attached to that creature" -> "Auras ...").
        format!(
            "{} attached to {}",
            pluralize_noun_phrase(head.trim()),
            tail.trim()
        )
    } else if let Some((head, tail)) = phrase.split_once(" of the chosen ") {
        // A chosen-characteristic qualifier is postpositive ("land of the
        // chosen land type" -> "lands of the chosen land type").
        format!("{} of the chosen {}", pluralize_noun_phrase(head.trim()), tail.trim())
    } else if let Some((head, tail)) = phrase.split_once(" in ")
        && (tail.ends_with(" hand") || tail.ends_with(" graveyard") || tail.ends_with(" library"))
    {
        // A zone locative is postpositive too ("card in that player's hand"
        // -> "cards in that player's hand").
        format!("{} in {}", pluralize_noun_phrase(head.trim()), tail.trim())
    } else {
        pluralize_noun_phrase(phrase)
    };
    for (singular, plural_noun) in [
        ("artifact", "artifacts"),
        ("battle", "battles"),
        ("card", "cards"),
        ("creature", "creatures"),
        ("enchantment", "enchantments"),
        ("land", "lands"),
        ("permanent", "permanents"),
        ("planeswalker", "planeswalkers"),
        ("spell", "spells"),
    ] {
        if plural == format!("{singular} you don't controls") {
            plural = format!("{plural_noun} you don't control");
        }
        if plural == format!("{singular} you controls") {
            plural = format!("{plural_noun} you control");
        }
        if plural == format!("{singular} an opponent controlss") {
            plural = format!("{plural_noun} an opponent controls");
        }
        if plural == format!("target {singular} an opponent controlss") {
            plural = format!("{plural_noun} target opponent controls");
        }
        if plural == format!("{singular} target opponent controlss") {
            plural = format!("{plural_noun} target opponent controls");
        }
        if plural == format!("{singular} that player controlss") {
            plural = format!("{plural_noun} that player controls");
        }
        if plural == format!("{singular} target player controlss") {
            plural = format!("{plural_noun} target player controls");
        }
        plural = plural.replace(
            &format!(" {singular} you don't controls"),
            &format!(" {plural_noun} you don't control"),
        );
        plural = plural.replace(
            &format!(" {singular} you controls"),
            &format!(" {plural_noun} you control"),
        );
        plural = plural.replace(
            &format!(" {singular} an opponent controlss"),
            &format!(" {plural_noun} an opponent controls"),
        );
        plural = plural.replace(
            &format!(" target {singular} an opponent controlss"),
            &format!(" {plural_noun} target opponent controls"),
        );
        plural = plural.replace(
            &format!(" {singular} target opponent controlss"),
            &format!(" {plural_noun} target opponent controls"),
        );
        plural = plural.replace(
            &format!(" {singular} that player controlss"),
            &format!(" {plural_noun} that player controls"),
        );
        plural = plural.replace(
            &format!(" {singular} target player controlss"),
            &format!(" {plural_noun} target player controls"),
        );
    }
    plural
}

/// "Prevent all damage <source> would deal [to <recipient>] this turn": the
/// authored source-subject form of an all-damage prevention shield.
pub(crate) fn describe_prevent_all_damage_source_would_deal(
    prevent_all: &crate::effects::PreventAllDamageEffect,
) -> Option<String> {
    fn describe_sources(filter: &ObjectFilter) -> String {
        if !filter.any_of.is_empty() {
            return filter
                .any_of
                .iter()
                .map(describe_sources)
                .collect::<Vec<_>>()
                .join(" and ");
        }
        let mut display = filter.clone();
        display.zone = None;
        let phrase = display.describe();
        let description = strip_leading_article(phrase.text()).trim();
        // "black sources": a closing generic "permanent" head gives way to
        // the "sources" noun.
        let description = match phrase.before_head_without_article() {
            Some(adjectives)
                if phrase.generic_head() == Some(ironsmith_core::filter_model::FilterHeadNoun::Permanent)
                    && phrase.after_head().is_some_and(str::is_empty)
                    && !adjectives.is_empty() =>
            {
                adjectives.trim_end()
            }
            _ => description,
        };
        if filter.card_types.is_empty() && filter.subtypes.is_empty() {
            format!("{description} sources")
        } else {
            pluralize_noun_phrase(description)
        }
    }
    let timing = if matches!(prevent_all.until, Until::EndOfTurn) {
        "this turn".to_owned()
    } else {
        describe_until(&prevent_all.until)
    };
    let damage = if prevent_all.damage_filter.combat_only {
        "combat damage"
    } else {
        "damage"
    };
    let source = if let Some(source_target) = &prevent_all.source_target {
        describe_choose_spec(source_target)
    } else {
        describe_sources(prevent_all.damage_filter.from_source.as_ref()?)
    };
    let recipient = match &prevent_all.target {
        crate::prevention::PreventionTarget::All => String::new(),
        target => format!(" to {}", describe_prevention_target(target)),
    };
    Some(format!("Prevent all {damage} {source} would deal{recipient} {timing}"))
}

/// "creatures you control gain landwalk until end of turn if a creature you
/// control has landwalk" (Concerted Effort): a temporary grant of the
/// variant-copying static, whose source objects lend every variant of one
/// keyword family (each landwalk, each protection quality).
fn describe_borrowed_keyword_variant_grant(
    effect: &crate::effects::ApplyContinuousEffect,
) -> Option<String> {
    if !effect.additional_modifications.is_empty()
        || !effect.runtime_modifications.is_empty()
        || effect.condition.is_some()
        || effect.until != Until::EndOfTurn
    {
        return None;
    }
    let crate::continuous::EffectTarget::Filter(recipients) = &effect.target else {
        return None;
    };
    let Some(crate::continuous::Modification::AddAbility(granted)) = effect.modification.as_ref()
    else {
        return None;
    };
    let ironsmith_core::StaticAbilityPayload::CopyStaticAbilityVariants(copy) =
        &granted.compiled_model()?.payload
    else {
        return None;
    };
    let [selector] = copy.selectors.as_slice() else {
        return None;
    };
    let keyword = crate::compiled_text::ast_render::static_variant_selector_keyword(*selector)?;
    let recipients = crate::compiled_text::pluralize_noun_phrase(&recipients.description());
    let condition = if copy.filter.controller == Some(PlayerFilter::You) {
        let mut source = copy.filter.clone();
        source.controller = None;
        source.zone = None;
        format!(
            "you control {} with {keyword}",
            with_indefinite_article(&source.description())
        )
    } else {
        format!(
            "{} has {keyword}",
            with_indefinite_article(&copy.filter.description())
        )
    };
    Some(format!(
        "{}gain {keyword}{} if {condition}",
        continuous_subject_lead(effect, &recipients),
        continuous_inline_duration(effect, "until end of turn")
    ))
}
