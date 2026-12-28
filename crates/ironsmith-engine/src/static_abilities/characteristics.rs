//! Characteristic-defining abilities.
//!
//! These abilities define characteristics of permanents like power/toughness
//! that are calculated dynamically.

use super::{StaticAbilityId, StaticAbilityKind};
use crate::continuous::{
    ContinuousEffect, EffectSourceType, EffectTarget, Modification, PtSublayer,
};
use crate::effect::Value;
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
use crate::runtime_display::describe_value;
use crate::target::ChooseSpec;

/// CR 707.9d: a copy exception supplying both P/T values excludes the donor's
/// P/T-defining ability. Call before adding abilities granted by the exception.
/// This is deliberately not part of ordinary P/T setting or mutate merging.
pub(crate) fn exclude_pt_cdas_from_copy(
    abilities: &mut std::sync::Arc<Vec<crate::ability::Ability>>,
    labels: &mut Vec<String>,
) {
    exclude_cdas_from_copy(abilities, labels, true, false, false);
}

/// CR 707.9d: replacement/retention exceptions exclude the corresponding
/// defining abilities. Additive type exceptions do not invoke this exclusion.
pub(crate) fn exclude_cdas_from_copy(
    abilities: &mut std::sync::Arc<Vec<crate::ability::Ability>>,
    labels: &mut Vec<String>,
    pt: bool,
    colors: bool,
    types: bool,
) {
    let excluded = |ability: &crate::ability::Ability| {
        matches!(&ability.kind, crate::ability::AbilityKind::Static(ability)
            if (pt && ability.id() == StaticAbilityId::CharacteristicDefiningPT)
                || (colors && ability.characteristic_defining_colors().is_some())
                || (types && (ability.is_changeling()
                    || ability.characteristic_defining_subtypes().is_some()
                    || ability.is_characteristic_defining_subtype_family())))
    };
    if !abilities.iter().any(excluded) {
        return;
    }
    // Labels are indexed by ability occurrence; preserve that alignment.
    let mut index = 0;
    labels.retain(|_| {
        let keep = abilities.get(index).is_some_and(|ability| !excluded(ability));
        index += 1;
        keep
    });
    std::sync::Arc::make_mut(abilities).retain(|ability| !excluded(ability));
}

/// CR 707.9b: an ability a copy exception grants ("except it has menace") is
/// part of the copiable values, so it is part of the rules text as well. Keep
/// the text and the per-ability labels in step with the ability list: the card
/// frame reads `compiled_card_text` whenever an object's current abilities equal
/// its copiable ones, so an ability added here without its line never shows.
/// `printed` is the exception's own wording for the ability, when known;
/// otherwise the line is the ability's runtime wording ("Menace").
pub(crate) fn add_copy_exception_ability(
    abilities: &mut std::sync::Arc<Vec<crate::ability::Ability>>,
    labels: &mut Vec<String>,
    text: &mut String,
    ability: crate::ability::Ability,
    printed: Option<&str>,
) {
    let labels_aligned = labels.len() == abilities.len();
    let line = printed.map(str::to_string).unwrap_or_else(|| {
        let wording = crate::runtime_display::ability_surface_text(&ability);
        let mut chars = wording.chars();
        chars
            .next()
            .map(|first| first.to_uppercase().chain(chars).collect())
            .unwrap_or_default()
    });
    std::sync::Arc::make_mut(abilities).push(ability);
    if labels_aligned {
        labels.push(line.clone());
    }
    let trimmed = text.trim_end().len();
    text.truncate(trimmed);
    if !text.is_empty() {
        text.push('\n');
    }
    text.push_str(&line);
}

/// Characteristic-defining ability for power/toughness.
///
/// These are applied in layer 7a before other P/T modifications.
/// Used for creatures like Tarmogoyf or Construct tokens from Urza's Saga.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacteristicDefiningPT {
    pub power: Value,
    pub toughness: Value,
}

impl CharacteristicDefiningPT {
    pub fn new(power: Value, toughness: Value) -> Self {
        Self { power, toughness }
    }

    /// Create a fixed P/T (e.g., for a token).
    pub fn fixed(power: i32, toughness: i32) -> Self {
        Self::new(Value::Fixed(power), Value::Fixed(toughness))
    }
}

impl StaticAbilityKind for CharacteristicDefiningPT {
    fn only_modifies_power_and_toughness(&self) -> bool {
        true
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CharacteristicDefiningPT
    }

    fn prefers_card_name_subject(&self) -> bool {
        self.power
            .has_surface_hint(ironsmith_core::ValueSurfaceHint::SourceNameSubject)
            || self
                .toughness
                .has_surface_hint(ironsmith_core::ValueSurfaceHint::SourceNameSubject)
    }

    fn display(&self) -> String {
        let describe_characteristic_value = |value: &Value| {
            describe_value(value).replace(&format!(" counters on {}", ironsmith_core::filter_model::this_src()), " counters on it")
        };
        if self.power.unhinted() == self.toughness.unhinted() {
            format!(
                "This creature's power and toughness are each equal to {}",
                describe_characteristic_value(&self.power)
            )
        } else if let Some(offset) = toughness_is_power_plus_fixed(&self.power, &self.toughness) {
            format!(
                "This creature's power is equal to {} and its toughness is equal to that number plus {}",
                describe_characteristic_value(&self.power),
                offset
            )
        } else if is_own_power(&self.power) {
            format!(
                "This creature's toughness is equal to {}",
                describe_characteristic_value(&self.toughness)
            )
        } else if is_own_toughness(&self.toughness) {
            format!(
                "This creature's power is equal to {}",
                describe_characteristic_value(&self.power)
            )
        } else {
            format!(
                "This creature's power is {}, and its toughness is {}",
                describe_characteristic_value(&self.power),
                describe_characteristic_value(&self.toughness)
            )
        }
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![
            ContinuousEffect::new(
                source,
                controller,
                EffectTarget::Specific(source), // Applies to itself
                Modification::SetPowerToughness {
                    power: self.power.clone(),
                    toughness: self.toughness.clone(),
                    sublayer: PtSublayer::CharacteristicDefining,
                },
            )
            .with_source_type(EffectSourceType::CharacteristicDefining),
        ]
    }
}

/// The source's own power, in either the authored (`SourcePower`) or lowered
/// (`PowerOf(Source)`) spelling — lowering rewrites the former into the latter,
/// so a display that only matches one form falls through to the generic
/// two-clause phrasing and prints a tautological "power is this power" half.
fn is_own_power(value: &Value) -> bool {
    match value.unhinted() {
        Value::SourcePower => true,
        Value::PowerOf(spec) => matches!(spec.unhinted(), ChooseSpec::Source),
        _ => false,
    }
}

/// The source's own toughness — see [`is_own_power`].
fn is_own_toughness(value: &Value) -> bool {
    match value.unhinted() {
        Value::SourceToughness => true,
        Value::ToughnessOf(spec) => matches!(spec.unhinted(), ChooseSpec::Source),
        _ => false,
    }
}

fn toughness_is_power_plus_fixed(power: &Value, toughness: &Value) -> Option<i32> {
    let power = power.unhinted();
    match toughness.unhinted() {
        Value::Add(left, right) if left.unhinted() == power => match right.unhinted() {
            Value::Fixed(offset) if *offset > 0 => Some(*offset),
            _ => None,
        },
        Value::Add(left, right) if right.unhinted() == power => match left.unhinted() {
            Value::Fixed(offset) if *offset > 0 => Some(*offset),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::target::ObjectFilter;
    use crate::target::PlayerFilter;

    #[test]
    fn test_characteristic_defining_pt() {
        let cdp = CharacteristicDefiningPT::fixed(3, 3);
        assert_eq!(cdp.id(), StaticAbilityId::CharacteristicDefiningPT);
    }

    #[test]
    fn named_source_surface_prefers_the_card_name_subject() {
        let value =
            Value::Fixed(3).with_surface_hint(ironsmith_core::ValueSurfaceHint::SourceNameSubject);
        let cdp = CharacteristicDefiningPT::new(value.clone(), value);

        assert!(cdp.prefers_card_name_subject());
    }

    #[test]
    fn test_generates_effects() {
        let cdp = CharacteristicDefiningPT::fixed(2, 2);
        let game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let source = ObjectId::from_raw(1);
        let controller = PlayerId::from_index(0);

        let effects = cdp.generate_effects(source, controller, &game);
        assert_eq!(effects.len(), 1);
        assert!(matches!(
            effects[0].source_type,
            EffectSourceType::CharacteristicDefining
        ));
    }

    #[test]
    fn count_characteristic_keeps_the_typed_creature_scope() {
        let filter = ObjectFilter::creature().you_control();
        let ability = CharacteristicDefiningPT::new(
            Value::Count(filter.clone()),
            Value::Count(filter.clone()),
        );

        assert_eq!(ability.power, Value::Count(filter.clone()));
        assert_eq!(ability.toughness, Value::Count(filter));
    }

    #[test]
    fn additive_count_characteristic_keeps_both_typed_terms() {
        let value = Value::Add(
            Box::new(Value::Fixed(2)),
            Box::new(Value::Count(ObjectFilter::creature().you_control())),
        );
        let ability = CharacteristicDefiningPT::new(value.clone(), value.clone());

        assert_eq!(ability.power, value);
        assert_eq!(ability.power, ability.toughness);
    }

    #[test]
    fn counter_characteristic_keeps_the_source_counter_type() {
        let value = Value::CountersOnSource(crate::object::CounterType::Time);
        let ability = CharacteristicDefiningPT::new(value.clone(), value.clone());

        assert_eq!(ability.power, value);
        assert_eq!(ability.power, ability.toughness);
    }

    #[test]
    fn power_only_characteristic_keeps_the_graveyard_scope() {
        let mut filter = ObjectFilter::land();
        filter.zone = Some(crate::zone::Zone::Graveyard);
        filter.owner = Some(PlayerFilter::You);
        let ability =
            CharacteristicDefiningPT::new(Value::Count(filter.clone()), Value::SourceToughness);

        assert_eq!(ability.power, Value::Count(filter));
        assert_eq!(ability.toughness, Value::SourceToughness);
    }

    #[test]
    fn toughness_only_characteristic_keeps_the_controlled_subtype_scope() {
        let filter = ObjectFilter::default()
            .with_subtype(crate::types::Subtype::Knight)
            .you_control();
        let ability =
            CharacteristicDefiningPT::new(Value::SourcePower, Value::Count(filter.clone()));

        assert_eq!(ability.power, Value::SourcePower);
        assert_eq!(ability.toughness, Value::Count(filter));
    }

    #[test]
    fn colored_count_characteristic_keeps_color_zone_and_owner() {
        let mut filter = ObjectFilter::default();
        filter.zone = Some(crate::zone::Zone::Graveyard);
        filter.owner = Some(PlayerFilter::You);
        filter.colors = Some(crate::color::ColorSet::BLACK);
        let ability =
            CharacteristicDefiningPT::new(Value::Count(filter.clone()), Value::Count(filter));

        let Value::Count(filter) = ability.power else {
            panic!("expected a typed count characteristic")
        };
        assert_eq!(filter.zone, Some(crate::zone::Zone::Graveyard));
        assert_eq!(filter.owner, Some(PlayerFilter::You));
        assert_eq!(filter.colors, Some(crate::color::ColorSet::BLACK));
    }
}
