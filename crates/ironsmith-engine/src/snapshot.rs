//! Unified object snapshot system.
//!
//! This module provides a comprehensive snapshot type that captures all relevant
//! object information for "last known information" (LKI) lookups. This is used when:
//!
//! - Triggers need to know what a creature looked like when it died
//! - Effects need to check characteristics of objects that have left the battlefield
//! - Resolution effects need to track target characteristics
//!
//! Per MTG rules:
//! - Rule 400.7h: LKI is used when a triggered ability refers to the characteristics
//!   of the object that triggered it but that object has left its previous zone.
//! - Rule 608.2h: If a spell or ability needs to use information about an object
//!   that has left a zone, it uses the object's last known information.

use std::sync::Arc;

use crate::ability::{Ability, AbilityKind};
use crate::card::LinkedFaceLayout;
use crate::color::ColorSet;
use crate::continuous::{CalculatedCharacteristics, ContinuousEffect};
use crate::ids::CardId;
use crate::ids::{ObjectId, PlayerId, StableId};
use crate::mana::ManaCost;
use crate::object::AuraAttachmentFilter;
use crate::object::{AttachmentTarget, CounterType, Object, ObjectKind};
use crate::player::ManaPool;
use crate::static_abilities::StaticAbilityId;
use crate::types::{CardType, Subtype, Supertype};
use crate::zone::Zone;

/// Immutable definition dependencies carried with an exact copied program.
/// This packet is transport evidence; it does not itself grant any ability.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize, serde::Deserialize))]
pub struct CopyDefinitionDependencies<A> {
    pub ability_counter_definitions: std::collections::BTreeMap<String, Vec<A>>,
    pub custom_subtypes: Vec<Subtype>,
}

fn absent_copy_definition_dependencies<A>() -> Option<CopyDefinitionDependencies<A>> { None }

impl<A:Clone> CopyDefinitionDependencies<A> {
    pub(crate) fn include(&mut self,other:&Self) {
        for (name,program) in &other.ability_counter_definitions {
            self.ability_counter_definitions.entry(name.clone()).or_insert_with(||program.clone());
        }
        for subtype in &other.custom_subtypes {if !self.custom_subtypes.contains(subtype){self.custom_subtypes.push(*subtype);}}
    }
}

/// The frozen layer-1 characteristics and their exact executable dependencies.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct CopiableValues {
    #[cfg_attr(feature = "serialization", serde(skip))]
    pub definition_dependencies: Option<CopyDefinitionDependencies<Ability>>,
    /// Copiable alternate half of a flip card or Room (not transform status).
    pub copy_face_layout: LinkedFaceLayout,
    /// Which printed half supplies the primary values of a copied Room.
    #[cfg_attr(feature = "serialization", serde(default, skip_serializing_if = "std::ops::Not::not"))]
    pub room_half_is_right: bool,
    pub other_copy_face: Option<Box<CopiableValues>>,
    #[cfg_attr(feature = "serialization", serde(skip))]
    pub alternative_casts: Vec<crate::alternative_cast::AlternativeCastingMethod>,
    #[cfg_attr(feature = "serialization", serde(skip))]
    pub optional_costs: Vec<crate::cost::OptionalCost>,

    pub name: String,
    pub mana_cost: Option<ManaCost>,
    pub compiled_card_text: String,
    /// The printed line each entry of `abilities` reads as (see `Object::ability_labels`).
    pub ability_labels: Vec<String>,
    pub power: Option<i32>,
    pub toughness: Option<i32>,
    pub card_types: Vec<CardType>,
    pub subtypes: Vec<Subtype>,
    pub supertypes: Vec<Supertype>,
    pub colors: ColorSet,
    pub loyalty: Option<u32>,
    /// Printed defense number, distinct from the source's remaining counters.
    pub defense: Option<u32>,
    /// Public claim snapshots intentionally omit executable abilities.
    /// Registered copy effects must use [`RetainedCopiableValues`] instead.
    #[cfg_attr(feature = "serialization", serde(skip))]
    pub abilities: Arc<Vec<Ability>>,
    /// Frozen layer-1 program; text changes are never copied into this value.
    #[cfg_attr(feature = "serialization", serde(skip))]
    pub spell_effect: SpellProgramState<crate::effect::Effect>,
    pub aura_attach_filter: Option<AuraAttachmentFilter>,
    /// The additional casting cost is an ability, including outside the stack (CR 113.2b).
    #[cfg_attr(feature = "serialization", serde(default, skip_serializing_if = "std::ops::Not::not"))]
    pub has_additional_casting_cost: bool,
}

/// Whether a frozen copy value has exact evidence of its spell program.
/// Historical payload omission is not evidence that there was no program.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize, serde::Deserialize))]
pub enum SpellProgramState<E> {
    Unavailable,
    Absent,
    Present(ironsmith_core::ResolutionProgram<E>),
}
impl<E> Default for SpellProgramState<E> {
    fn default() -> Self { Self::Unavailable }
}
impl<E> SpellProgramState<E> {
    pub fn from_option(program: Option<ironsmith_core::ResolutionProgram<E>>) -> Self {
        match program {
            Some(program) if !program.has_complete_definition() => Self::Unavailable,
            Some(program) => Self::Present(program), None => Self::Absent,
        }
    }
    pub fn is_unavailable(&self) -> bool { matches!(self, Self::Unavailable) }
    pub fn has_program(&self) -> bool { matches!(self, Self::Present(_)) }
    pub fn has_complete_definition(&self) -> bool {
        match self { Self::Unavailable => false, Self::Absent => true,
            Self::Present(program) => program.has_complete_definition() }
    }
    pub fn try_map_effects<F: Clone, Error>(self, map: impl FnMut(E) -> Result<F, Error>)
        -> Result<SpellProgramState<F>, Error>
    {
        Ok(match self {
            Self::Unavailable => SpellProgramState::Unavailable,
            Self::Absent => SpellProgramState::Absent,
            Self::Present(program) => SpellProgramState::Present(program.try_map_effects(map)?),
        })
    }
}

/// Lossless copy-effect payload, separate from public claim snapshots.
/// Every executable ability must be translated successfully by the owning codec.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(
    feature = "serialization",
    derive(serde::Serialize, serde::Deserialize)
)]
// `spell_effect` defaults to `Unavailable` for any `E`; serde would otherwise
// infer an `E: Default` bound from its `default` attribute.
#[cfg_attr(
    feature = "serialization",
    serde(bound(deserialize = "A: serde::Deserialize<'de>, E: serde::Deserialize<'de>, C: serde::Deserialize<'de>"))
)]
pub struct RetainedCopiableValues<A, E = (), C = ()> {
    #[cfg_attr(feature = "serialization", serde(default = "absent_copy_definition_dependencies", skip_serializing_if = "Option::is_none"))]
    pub definition_dependencies: Option<CopyDefinitionDependencies<A>>,
    #[cfg_attr(feature = "serialization", serde(default))]
    pub copy_face_layout: LinkedFaceLayout,
    /// Which printed half supplies the primary values of a copied Room.
    #[cfg_attr(feature = "serialization", serde(default, skip_serializing_if = "std::ops::Not::not"))]
    pub room_half_is_right: bool,
    #[cfg_attr(feature = "serialization", serde(default))]
    pub other_copy_face: Option<Box<RetainedCopiableValues<A, E, C>>>,
    #[cfg_attr(feature = "serialization", serde(default))]
    pub alternative_casts: Vec<ironsmith_core::AlternativeCastingMethod<E, C, ironsmith_core::ThisSpellCostCondition>>,
    #[cfg_attr(feature = "serialization", serde(default))]
    pub optional_costs: Vec<ironsmith_core::OptionalCost<C>>,

    pub name: String,
    #[cfg_attr(
        feature = "serialization",
        serde(deserialize_with = "deserialize_present_optional")
    )]
    pub mana_cost: Option<ManaCost>,
    pub compiled_card_text: String,
    pub ability_labels: Vec<String>,
    #[cfg_attr(
        feature = "serialization",
        serde(deserialize_with = "deserialize_present_optional")
    )]
    pub power: Option<i32>,
    #[cfg_attr(
        feature = "serialization",
        serde(deserialize_with = "deserialize_present_optional")
    )]
    pub toughness: Option<i32>,
    pub card_types: Vec<CardType>,
    pub subtypes: Vec<Subtype>,
    pub supertypes: Vec<Supertype>,
    pub colors: ColorSet,
    #[cfg_attr(
        feature = "serialization",
        serde(deserialize_with = "deserialize_present_optional")
    )]
    pub loyalty: Option<u32>,
    #[cfg_attr(
        feature = "serialization",
        serde(deserialize_with = "deserialize_present_optional")
    )]
    pub defense: Option<u32>,
    pub abilities: Vec<A>,
    /// Absent in earlier artifact6/checkpoint3/audit19 payloads, which did not
    /// retain a spell program in a permanent's frozen copy-value envelope.
    #[cfg_attr(feature = "serialization", serde(default, skip_serializing_if = "SpellProgramState::is_unavailable"))]
    pub spell_effect: SpellProgramState<E>,
    #[cfg_attr(
        feature = "serialization",
        serde(deserialize_with = "deserialize_present_optional")
    )]
    pub aura_attach_filter: Option<AuraAttachmentFilter>,
    /// The additional casting cost is an ability, including outside the stack (CR 113.2b).
    #[cfg_attr(feature = "serialization", serde(default, skip_serializing_if = "std::ops::Not::not"))]
    pub has_additional_casting_cost: bool,
}

/// An optional characteristic must be explicitly present, including as null.
/// A truncated payload cannot silently erase it by using serde's Option default.
#[cfg(feature = "serialization")]
fn deserialize_present_optional<'de, T, D>(deserializer: D) -> Result<Option<T>, D::Error>
where
    T: serde::Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    <Option<T> as serde::Deserialize<'de>>::deserialize(deserializer)
}

impl<A, E, C> RetainedCopiableValues<A, E, C> {
    pub fn try_map_abilities<B, Error>(self, mut map: impl FnMut(A) -> Result<B, Error>)
        -> Result<RetainedCopiableValues<B, E, C>, Error>
    { self.map_abilities_inner(&mut map) }
    fn map_abilities_inner<B, Error>(self, map: &mut dyn FnMut(A) -> Result<B, Error>)
        -> Result<RetainedCopiableValues<B, E, C>, Error>
    {
        let Self { definition_dependencies, has_additional_casting_cost, name, mana_cost, compiled_card_text, ability_labels, power, toughness, card_types, subtypes, supertypes, colors, loyalty, defense, aura_attach_filter, copy_face_layout, room_half_is_right, abilities, spell_effect, alternative_casts, optional_costs, other_copy_face } = self;
        let definition_dependencies=definition_dependencies.map(|dependencies|Ok::<_,Error>(CopyDefinitionDependencies {
            ability_counter_definitions: dependencies.ability_counter_definitions.into_iter().map(|(name,program)|Ok((name,program.into_iter().map(&mut *map).collect::<Result<Vec<_>,_>>()?))).collect::<Result<_,Error>>()?,
            custom_subtypes:dependencies.custom_subtypes,
        })).transpose()?;
        Ok(RetainedCopiableValues { definition_dependencies, has_additional_casting_cost, name, mana_cost, compiled_card_text, ability_labels, power, toughness, card_types, subtypes, supertypes, colors, loyalty, defense, aura_attach_filter, copy_face_layout, room_half_is_right, abilities: abilities.into_iter().map(&mut *map).collect::<Result<Vec<_>, _>>()?, spell_effect: spell_effect,
            alternative_casts: alternative_casts, optional_costs: optional_costs,
            other_copy_face: other_copy_face.map(|face| face.map_abilities_inner(map).map(Box::new)).transpose()?,
        })
    }
}
impl<A, E, C> RetainedCopiableValues<A, E, C> {
    pub fn try_map_effects<F: Clone, Error>(self, mut map: impl FnMut(E) -> Result<F, Error>)
        -> Result<RetainedCopiableValues<A, F, C>, Error> where C: Clone + ironsmith_core::CostComponent
    { self.map_effects_inner(&mut map) }
    fn map_effects_inner<F: Clone, Error>(self, map: &mut dyn FnMut(E) -> Result<F, Error>)
        -> Result<RetainedCopiableValues<A, F, C>, Error> where C: Clone + ironsmith_core::CostComponent
    {
        let Self { definition_dependencies, has_additional_casting_cost, name, mana_cost, compiled_card_text, ability_labels, power, toughness, card_types, subtypes, supertypes, colors, loyalty, defense, aura_attach_filter, copy_face_layout, room_half_is_right, abilities, spell_effect, alternative_casts, optional_costs, other_copy_face } = self;
        Ok(RetainedCopiableValues { definition_dependencies, has_additional_casting_cost, name, mana_cost, compiled_card_text, ability_labels, power, toughness, card_types, subtypes, supertypes, colors, loyalty, defense, aura_attach_filter, copy_face_layout, room_half_is_right, abilities: abilities, spell_effect: spell_effect.try_map_effects(&mut *map)?,
            alternative_casts: alternative_casts.into_iter().map(|value| value.try_map(&mut *map, Ok)).collect::<Result<Vec<_>, _>>()?, optional_costs: optional_costs,
            other_copy_face: other_copy_face.map(|face| face.map_effects_inner(map).map(Box::new)).transpose()?,
        })
    }
}
impl<A, E, C> RetainedCopiableValues<A, E, C> {
    pub fn try_map_costs<D, Error>(self, mut map: impl FnMut(C) -> Result<D, Error>)
        -> Result<RetainedCopiableValues<A, E, D>, Error> where C: Clone + ironsmith_core::CostComponent, D: ironsmith_core::CostComponent
    { self.map_costs_inner(&mut map) }
    fn map_costs_inner<D, Error>(self, map: &mut dyn FnMut(C) -> Result<D, Error>)
        -> Result<RetainedCopiableValues<A, E, D>, Error> where C: Clone + ironsmith_core::CostComponent, D: ironsmith_core::CostComponent
    {
        let Self { definition_dependencies, has_additional_casting_cost, name, mana_cost, compiled_card_text, ability_labels, power, toughness, card_types, subtypes, supertypes, colors, loyalty, defense, aura_attach_filter, copy_face_layout, room_half_is_right, abilities, spell_effect, alternative_casts, optional_costs, other_copy_face } = self;
        Ok(RetainedCopiableValues { definition_dependencies, has_additional_casting_cost, name, mana_cost, compiled_card_text, ability_labels, power, toughness, card_types, subtypes, supertypes, colors, loyalty, defense, aura_attach_filter, copy_face_layout, room_half_is_right, abilities: abilities, spell_effect: spell_effect,
            alternative_casts: alternative_casts.into_iter().map(|value| value.try_map(Ok, &mut *map)).collect::<Result<Vec<_>, _>>()?, optional_costs: optional_costs.into_iter().map(|value| value.try_map(&mut *map)).collect::<Result<Vec<_>, _>>()?,
            other_copy_face: other_copy_face.map(|face| face.map_costs_inner(map).map(Box::new)).transpose()?,
        })
    }
}
impl From<CopiableValues> for RetainedCopiableValues<Ability, crate::effect::Effect, crate::costs::Cost> {
    fn from(values: CopiableValues) -> Self {
        let CopiableValues {
            definition_dependencies, copy_face_layout, room_half_is_right, has_additional_casting_cost, alternative_casts, optional_costs,
            other_copy_face,
            name,
            mana_cost,
            compiled_card_text,
            ability_labels,
            power,
            toughness,
            card_types,
            subtypes,
            supertypes,
            colors,
            loyalty,
            defense,
            abilities,
            spell_effect,
            aura_attach_filter,
        } = values;
        Self {
            definition_dependencies, copy_face_layout, room_half_is_right, has_additional_casting_cost, alternative_casts, optional_costs,
            other_copy_face: other_copy_face.map(|face| Box::new((*face).into())),
            name,
            mana_cost,
            compiled_card_text,
            ability_labels,
            power,
            toughness,
            card_types,
            subtypes,
            supertypes,
            colors,
            loyalty,
            defense,
            abilities: abilities.iter().cloned().collect(),
            spell_effect,
            aura_attach_filter,
        }
    }
}

impl From<RetainedCopiableValues<Ability, crate::effect::Effect, crate::costs::Cost>> for CopiableValues {
    fn from(values: RetainedCopiableValues<Ability, crate::effect::Effect, crate::costs::Cost>) -> Self {
        let RetainedCopiableValues {
            definition_dependencies, copy_face_layout, room_half_is_right, has_additional_casting_cost, alternative_casts, optional_costs,
            other_copy_face,
            name,
            mana_cost,
            compiled_card_text,
            ability_labels,
            power,
            toughness,
            card_types,
            subtypes,
            supertypes,
            colors,
            loyalty,
            defense,
            abilities,
            spell_effect,
            aura_attach_filter,
        } = values;
        Self {
            definition_dependencies, copy_face_layout, room_half_is_right, has_additional_casting_cost, alternative_casts, optional_costs,
            other_copy_face: other_copy_face.map(|face| Box::new((*face).into())),
            name,
            mana_cost,
            compiled_card_text,
            ability_labels,
            power,
            toughness,
            card_types,
            subtypes,
            supertypes,
            colors,
            loyalty,
            defense,
            abilities: Arc::new(abilities),
            spell_effect,
            aura_attach_filter,
        }
    }
}

/// CR 607.1d and 707.14. The granted ability is copiable. Only its
/// original instance can refer to the name noted by the granting ability.
/// An empty exact capture also prevents falling back to the recipient's tags.
fn abilities_for_copy(mut abilities: Arc<Vec<Ability>>) -> Arc<Vec<Ability>> {
    for index in 0..abilities.len() {
        let program = match &abilities[index].kind {
            AbilityKind::Activated(a) => &a.effects,
            AbilityKind::Triggered(a) => &a.effects,
            _ => continue,
        };
        if program.captured_object_references.is_empty() {
            continue;
        }
        let named = crate::resolution::named_copy_cast_tags(program);
        if !program.captured_object_references.iter().any(|(tag, ids)| !ids.is_empty() && named.contains(tag)) {
            continue;
        }
        let program = match &mut Arc::make_mut(&mut abilities)[index].kind {
            AbilityKind::Activated(a) => &mut a.effects,
            AbilityKind::Triggered(a) => &mut a.effects,
            _ => unreachable!(),
        };
        for (tag, ids) in &mut program.captured_object_references {
            if named.contains(tag) {
                ids.clear();
            }
        }
    }
    abilities
}

fn retained_copiable_name(name: &str, alternate: Option<&str>) -> String {
    if crate::filter::name_is_nameless(name) {
        return name.to_string();
    }
    match alternate {
        Some(other) if !name.split(" // ").any(|part| part.trim() == other) => format!("{name} // {other}"),
        _ => name.to_string(),
    }
}

impl CopiableValues {
    pub(crate) fn has_casting_ability(&self) -> bool {
        self.has_additional_casting_cost || !self.alternative_casts.is_empty() || !self.optional_costs.is_empty()
    }

    pub fn from_object(obj: &Object) -> Self {
        let bestow_restore = obj.bestow_cast_state.as_ref();
        // A station P/T box is part of its symbol's ability. Copy that ability
        // and let its continuous effect set P/T in the appropriate striation.
        let station_pt = obj.base_power.is_some() && obj.abilities.iter().any(|ability| {
            use crate::ability::AbilityKind;
            match &ability.kind {
                AbilityKind::Static(ability) => ability.compiled_model().is_some_and(|model|
                    model.label.starts_with(ironsmith_core::static_ability_model::STATION_THRESHOLD_STATIC_LABEL_PREFIX)),
                AbilityKind::Activated(ability) => ability.effects.keyword.as_deref() == Some("station"),
                _ => false,
            }
        });
        Self {
            definition_dependencies: if obj.face_down_cast_state.is_some() { Some(CopyDefinitionDependencies{ability_counter_definitions:Default::default(),custom_subtypes:Vec::new()}) } else {
                obj.copied_face_values.as_ref().and_then(|values|values.definition_dependencies.clone())
                    .or_else(||Some(obj.source_definition_dependencies()))
            },
            room_half_is_right: obj.face_down_cast_state.is_none() && obj.room_current_half_is_right(),
            copy_face_layout: if obj.face_down_cast_state.is_some() { LinkedFaceLayout::None } else { obj.copied_face_values.as_ref().map_or(LinkedFaceLayout::None, |values| values.copy_face_layout) },
            other_copy_face: if obj.face_down_cast_state.is_some() { None } else { obj.copied_face_values.as_ref().and_then(|values| values.other_copy_face.clone()) },
            has_additional_casting_cost: obj.face_down_cast_state.is_none() && !obj.additional_cost.is_free(),
            alternative_casts: if obj.face_down_cast_state.is_some() { Vec::new() } else { obj.alternative_casts.to_vec() },
            optional_costs: if obj.face_down_cast_state.is_some() { Vec::new() } else { obj.authored_optional_costs().to_vec() },
            name: retained_copiable_name(&obj.name, obj.split_other_half_name()),
            mana_cost: obj.mana_cost_owned(),
            compiled_card_text: obj.compiled_card_text.to_string(),
            ability_labels: obj.ability_labels.to_vec(),
            power: obj.base_power.filter(|_| !station_pt).map(|power| power.base_value()),
            toughness: obj.base_toughness.filter(|_| !station_pt).map(|toughness| toughness.base_value()),
            card_types: bestow_restore
                .map(|restore| restore.card_types.to_vec())
                .unwrap_or_else(|| obj.card_types.to_vec()),
            subtypes: bestow_restore
                .map(|restore| restore.subtypes.to_vec())
                .unwrap_or_else(|| obj.subtypes.to_vec()),
            supertypes: obj.supertypes.to_vec(),
            colors: obj.copiable_colors(),
            loyalty: obj.base_loyalty,
            defense: obj.base_defense,
            abilities: abilities_for_copy(obj.materialized_copiable_abilities()),
            spell_effect: SpellProgramState::from_option(bestow_restore.map(|restore| restore.spell_effect.clone())
                .unwrap_or_else(|| obj.spell_effect.clone()).map(|program| program.to_owned_value())),
            aura_attach_filter: if let Some(restore) = bestow_restore {
                restore
                    .aura_attach_filter
                    .as_ref()
                    .map(|filter| filter.to_owned_value())
            } else {
                obj.aura_attach_filter_owned()
            },
        }
    }

    /// Printed linked characteristics are part of the copy envelope. A frozen
    /// copy already supplies its own envelope, including the absence of a half.
    pub(crate) fn from_object_with_linked_face(
        object: &Object,
        game: &crate::game_state::GameState,
    ) -> Self {
        let values = if game.is_room_fully_unlocked(object.id) {
            object.split_combined.as_ref().and_then(|combined| combined.unfused_half.as_deref())
                .cloned().unwrap_or_else(|| Self::from_object(object))
        } else { Self::from_object(object) };
        Self::with_linked_face(values, object, game)
    }

    /// `from_object_with_linked_face` given `from_object(object)` already
    /// built and shared. Most cards have no linked face to add, and then the
    /// shared values are returned as they are.
    pub(crate) fn shared_with_linked_face(
        base: &Arc<Self>,
        object: &Object,
        game: &crate::game_state::GameState,
    ) -> Arc<Self> {
        let unfused = if game.is_room_fully_unlocked(object.id) {
            object.split_combined.as_ref().and_then(|combined| combined.unfused_half.as_deref())
        } else { None };
        let unchanged = || unfused.map_or_else(|| Arc::clone(base), |half| Arc::new(half.clone()));
        // The same three exits as `with_linked_face`, taken before copying.
        if object.copied_face_values.is_some() || object.face_down_cast_state.is_some() {
            return unchanged();
        }
        let Some(other) = game.linked_face_definition_by_name_or_id(
            object.other_face_name.as_deref(), object.other_face,
        ) else { return unchanged(); };
        if !matches!(object.linked_face_layout,
            LinkedFaceLayout::Flip | LinkedFaceLayout::Split
                | LinkedFaceLayout::Prepare | LinkedFaceLayout::TransformLike)
            && !other.card.subtypes.contains(&Subtype::Adventure)
        {
            return unchanged();
        }
        let values = unfused.cloned().unwrap_or_else(|| base.as_ref().clone());
        Arc::new(Self::with_linked_face(values, object, game))
    }

    fn with_linked_face(
        mut values: Self,
        object: &Object,
        game: &crate::game_state::GameState,
    ) -> Self {
        if object.copied_face_values.is_some() || object.face_down_cast_state.is_some() {
            return values;
        }
        let Some(other) = game.linked_face_definition_by_name_or_id(
            object.other_face_name.as_deref(), object.other_face,
        ) else { return values; };
        if !matches!(object.linked_face_layout,
            LinkedFaceLayout::Flip | LinkedFaceLayout::Split
                | LinkedFaceLayout::Prepare | LinkedFaceLayout::TransformLike)
            && !other.card.subtypes.contains(&Subtype::Adventure)
        {
            return values;
        }
        values.copy_face_layout = object.linked_face_layout;
        let other = Object::from_card_definition(
            ObjectId::from_raw(0), &other, object.owner, object.zone,
        );
        let mut other_values = Self::from_object(&other);
        // CR 710.1c: flipped characteristics keep the normal cost and color.
        if object.linked_face_layout == LinkedFaceLayout::Flip {
            other_values.mana_cost = values.mana_cost.clone();
            other_values.colors = values.colors;
        }
        if let Some(merged) = game.merged_permanent(object.stable_id) {
            for component in merged.components.iter().skip(1).filter(|component| !component.face_down) {
                if let Some(dependencies)=Self::from_object(&component.object).definition_dependencies {
                    if let Some(packet)=&mut other_values.definition_dependencies{packet.include(&dependencies);}else{other_values.definition_dependencies=Some(dependencies);}
                }
                Arc::make_mut(&mut other_values.abilities).extend(component.object.abilities.iter().cloned());
                other_values.ability_labels.extend(component.object.ability_labels.iter().cloned());
                other_values.has_additional_casting_cost |= !component.object.additional_cost.is_free();
                other_values.alternative_casts.extend(component.object.alternative_casts.iter().cloned());
                other_values.optional_costs.extend(component.object.optional_costs.iter().cloned());
            }
        }
        values.other_copy_face = Some(Box::new(other_values));
        values
    }

    /// Copy a retained spell as it last existed on the stack. Unlike a
    /// permanent-copy capture, Bestow's cast overlay is part of this envelope.
    /// Live spell owners first freeze layer 1; this adapter then preserves
    /// that frozen object without consulting its pre-cast restore payload.
    pub(crate) fn from_spell_object(obj: &Object) -> Self {
        let mut values = Self::from_object(obj);
        values.card_types = obj.card_types.to_vec();
        values.subtypes = obj.subtypes.to_vec();
        values.abilities = abilities_for_copy(obj.abilities.clone());
        values.spell_effect = SpellProgramState::from_option(obj.spell_effect_owned());
        values.aura_attach_filter = obj.aura_attach_filter_owned();
        values
    }

    pub fn from_calculated(chars: &CalculatedCharacteristics) -> Self {
        Self {
            definition_dependencies: chars.copy_values.as_ref().and_then(|values|values.definition_dependencies.clone()),
            room_half_is_right: chars.copy_values.as_ref().is_some_and(|v| v.room_half_is_right),
            copy_face_layout: chars.copy_values.as_ref().map_or(LinkedFaceLayout::None, |values| values.copy_face_layout),
            other_copy_face: chars.copy_values.as_ref().and_then(|values| values.other_copy_face.clone()),
            has_additional_casting_cost: chars.copy_values.as_ref().is_some_and(|v| v.has_additional_casting_cost),
            alternative_casts: chars.copy_values.as_ref().map_or_else(Vec::new, |values| values.alternative_casts.clone()),
            optional_costs: chars.copy_values.as_ref().map_or_else(Vec::new, |values| values.optional_costs.clone()),
            name: retained_copiable_name(&chars.name, chars.alternate_name()),
            mana_cost: chars.mana_cost.as_deref().cloned(),
            compiled_card_text: chars.compiled_card_text.to_string(),
            ability_labels: chars.ability_labels.to_vec(),
            power: chars.power,
            toughness: chars.toughness,
            card_types: chars.card_types.to_vec(),
            subtypes: chars.subtypes.to_vec(),
            supertypes: chars.supertypes.to_vec(),
            colors: chars.colors,
            loyalty: chars.loyalty,
            defense: chars.defense,
            abilities: abilities_for_copy(chars.abilities.shared()),
            spell_effect: chars.spell_effect.as_ref().clone(),
            aura_attach_filter: chars.aura_attach_filter.clone(),
        }
    }
}

/// A comprehensive snapshot of an object's state.
///
/// This unified type replaces the previous separate snapshot types.
///
/// It captures all relevant fields from an Object for LKI purposes.
///
/// With the `serialization` feature the snapshot has a serde encoding used by
/// the hidden-claim ledger of peer matches. The encoding omits the two fields
/// that cannot (or must not) travel: compiled `abilities` and the secretly
/// chosen subtype. It is lossless only for snapshots in public claim form
/// ([`ObjectSnapshot::is_public_claim_form`]); encoders must check that.
///
/// A snapshot travels through event records, cost bindings and lookback data.
/// Share the entire observation, detaching only when a caller edits its copy.
#[derive(Clone, PartialEq)]
pub struct ObjectSnapshot(Arc<ObjectSnapshotFields>);

#[cfg(feature = "serialization")]
impl serde::Serialize for ObjectSnapshot {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.as_ref().serialize(serializer)
    }
}

#[cfg(feature = "serialization")]
impl<'de> serde::Deserialize<'de> for ObjectSnapshot {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        ObjectSnapshotFields::deserialize(deserializer).map(Self::from)
    }
}

impl From<ObjectSnapshotFields> for ObjectSnapshot {
    fn from(fields: ObjectSnapshotFields) -> Self {
        Self(Arc::new(fields))
    }
}

impl std::ops::Deref for ObjectSnapshot {
    type Target = ObjectSnapshotFields;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for ObjectSnapshot {
    fn deref_mut(&mut self) -> &mut Self::Target {
        Arc::make_mut(&mut self.0)
    }
}

impl std::fmt::Debug for ObjectSnapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl ObjectSnapshot {
    /// Cached deterministic fingerprint over all snapshot fields.
    ///
    /// `ObjectSnapshot` wraps an immutable `Arc<ObjectSnapshotFields>` and
    /// mutates only through `Arc::make_mut`, which dissociates any cached
    /// `Weak` handle. Pointer addresses are never hashed into the digest.
    /// Expensive immutable `Arc` subfields (abilities, definitions, spell
    /// programs) are cached separately so newly captured snapshots of cards
    /// sharing the same printed definitions avoid re-formatting `Ability` trees.
    pub(crate) fn fingerprint(&self) -> u64 {
        use std::cell::RefCell;
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        use std::sync::Weak;

        thread_local! {
            static SNAP_FP: RefCell<rustc_hash::FxHashMap<usize, (Weak<ObjectSnapshotFields>, u64)>> =
                Default::default();
            static ABILITIES_FP: RefCell<rustc_hash::FxHashMap<usize, (Weak<Vec<Ability>>, u64)>> =
                Default::default();
            static ORIGINS_FP: RefCell<rustc_hash::FxHashMap<usize, (Weak<Vec<crate::continuous::AbilityOrigin>>, u64)>> =
                Default::default();
            static META_FP: RefCell<rustc_hash::FxHashMap<usize, (Weak<crate::object::SourceDefinitionMetadata>, u64)>> =
                Default::default();
            static CARD_DEF_FP: RefCell<rustc_hash::FxHashMap<usize, (Weak<crate::cards::CardDefinition>, u64)>> =
                Default::default();
        }

        fn hash_abilities_arc(abilities: &Arc<Vec<Ability>>, hasher: &mut DefaultHasher) {
            let key = Arc::as_ptr(abilities) as usize;
            let fp = ABILITIES_FP.with(|cache| {
                cache.borrow().get(&key).and_then(|(w, fp)| {
                    w.upgrade().filter(|live| Arc::ptr_eq(live, abilities)).map(|_| *fp)
                })
            }).unwrap_or_else(|| {
                let mut inner = DefaultHasher::default();
                crate::trigger_identity::hash_debug(&mut inner, abilities.as_ref())
                    .expect("hash-only formatting is infallible");
                let fp = inner.finish();
                ABILITIES_FP.with(|cache| {
                    let mut cache = cache.borrow_mut();
                    if cache.len() >= 4096 {
                        cache.retain(|_, (w, _)| w.strong_count() != 0);
                        if cache.len() >= 4096 {
                            cache.clear();
                        }
                    }
                    cache.insert(key, (Arc::downgrade(abilities), fp));
                });
                fp
            });
            fp.hash(hasher);
        }

        fn hash_copiable_values(cv: &CopiableValues, hasher: &mut DefaultHasher) {
            crate::trigger_identity::hash_debug(hasher, &cv.definition_dependencies)
                .expect("hash-only formatting is infallible");
            crate::trigger_identity::hash_debug(hasher, &cv.copy_face_layout)
                .expect("hash-only formatting is infallible");
            cv.room_half_is_right.hash(hasher);
            match &cv.other_copy_face {
                Some(other) => {
                    1u8.hash(hasher);
                    hash_copiable_values(other, hasher);
                }
                None => 0u8.hash(hasher),
            }
            crate::trigger_identity::hash_debug(hasher, &cv.alternative_casts)
                .expect("hash-only formatting is infallible");
            crate::trigger_identity::hash_debug(hasher, &cv.optional_costs)
                .expect("hash-only formatting is infallible");
            cv.name.hash(hasher);
            crate::trigger_identity::hash_debug(hasher, &cv.mana_cost)
                .expect("hash-only formatting is infallible");
            cv.compiled_card_text.hash(hasher);
            cv.ability_labels.hash(hasher);
            cv.power.hash(hasher);
            cv.toughness.hash(hasher);
            cv.card_types.hash(hasher);
            cv.subtypes.hash(hasher);
            cv.supertypes.hash(hasher);
            cv.colors.hash(hasher);
            cv.loyalty.hash(hasher);
            cv.defense.hash(hasher);
            hash_abilities_arc(&cv.abilities, hasher);
            crate::trigger_identity::hash_debug(hasher, &cv.spell_effect)
                .expect("hash-only formatting is infallible");
            crate::trigger_identity::hash_debug(hasher, &cv.aura_attach_filter)
                .expect("hash-only formatting is infallible");
            cv.has_additional_casting_cost.hash(hasher);
        }

        fn hash_snapshot_map(
            map: &std::collections::HashMap<crate::tag::TagKey, Vec<ObjectSnapshot>>,
            hasher: &mut DefaultHasher,
        ) {
            if map.is_empty() {
                0usize.hash(hasher);
                return;
            }
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_by_key(|(k, _)| k.as_str());
            entries.len().hash(hasher);
            for (k, vs) in entries {
                k.hash(hasher);
                vs.len().hash(hasher);
                for s in vs {
                    s.fingerprint().hash(hasher);
                }
            }
        }

        let key = Arc::as_ptr(&self.0) as usize;
        if let Some(fp) = SNAP_FP.with(|cache| {
            cache.borrow().get(&key).and_then(|(weak, fp)| {
                weak.upgrade()
                    .filter(|live| Arc::ptr_eq(live, &self.0))
                    .map(|_| *fp)
            })
        }) {
            return fp;
        }
        let s = self.0.as_ref();
        let mut h = DefaultHasher::default();
        crate::trigger_identity::hash_debug(&mut h, &s.stack_kind)
            .expect("hash-only formatting is infallible");
        s.chosen_subtype.hash(&mut h);
        s.chosen_card_type.hash(&mut h);
        crate::trigger_identity::hash_debug(&mut h, &s.numeric_choice_memory)
            .expect("hash-only formatting is infallible");
        match &s.chosen_object {
            Some(obj) => {
                1u8.hash(&mut h);
                obj.fingerprint().hash(&mut h);
            }
            None => 0u8.hash(&mut h),
        }
        s.secret_chosen_subtype.hash(&mut h);
        s.object_id.hash(&mut h);
        s.stable_id.hash(&mut h);
        crate::trigger_identity::hash_debug(&mut h, &s.kind)
            .expect("hash-only formatting is infallible");
        s.card.hash(&mut h);
        s.controller.hash(&mut h);
        s.owner.hash(&mut h);
        s.name.hash(&mut h);
        s.first_printed_set_name.hash(&mut h);
        crate::trigger_identity::hash_debug(&mut h, &s.mana_cost)
            .expect("hash-only formatting is infallible");
        s.colors.hash(&mut h);
        s.supertypes.hash(&mut h);
        s.card_types.hash(&mut h);
        s.subtypes.hash(&mut h);
        s.compiled_card_text.hash(&mut h);
        s.ability_labels.hash(&mut h);
        s.other_face.hash(&mut h);
        s.other_face_name.hash(&mut h);
        crate::trigger_identity::hash_debug(&mut h, &s.linked_face_layout)
            .expect("hash-only formatting is infallible");
        s.linked_face_mana_value.hash(&mut h);
        s.power.hash(&mut h);
        s.toughness.hash(&mut h);
        s.base_power.hash(&mut h);
        s.base_toughness.hash(&mut h);
        s.loyalty.hash(&mut h);
        s.defense.hash(&mut h);
        s.has_casting_ability.hash(&mut h);
        hash_abilities_arc(&s.abilities, &mut h);
        match &s.ability_origins {
            Some(origins) => {
                1u8.hash(&mut h);
                let okey = Arc::as_ptr(origins) as usize;
                let fp = ORIGINS_FP.with(|cache| {
                    cache.borrow().get(&okey).and_then(|(w, fp)| {
                        w.upgrade().filter(|live| Arc::ptr_eq(live, origins)).map(|_| *fp)
                    })
                }).unwrap_or_else(|| {
                    let mut inner = DefaultHasher::default();
                    crate::trigger_identity::hash_debug(&mut inner, origins.as_ref())
                        .expect("hash-only formatting is infallible");
                    let fp = inner.finish();
                    ORIGINS_FP.with(|cache| {
                        let mut cache = cache.borrow_mut();
                        if cache.len() >= 4096 {
                            cache.retain(|_, (w, _)| w.strong_count() != 0);
                            if cache.len() >= 4096 {
                                cache.clear();
                            }
                        }
                        cache.insert(okey, (Arc::downgrade(origins), fp));
                    });
                    fp
                });
                fp.hash(&mut h);
            }
            None => 0u8.hash(&mut h),
        }
        s.queued_ability_slot.hash(&mut h);
        match &s.source_definition_metadata {
            Some(meta) => {
                1u8.hash(&mut h);
                let mkey = Arc::as_ptr(meta) as usize;
                let fp = META_FP.with(|cache| {
                    cache.borrow().get(&mkey).and_then(|(w, fp)| {
                        w.upgrade().filter(|live| Arc::ptr_eq(live, meta)).map(|_| *fp)
                    })
                }).unwrap_or_else(|| {
                    let mut inner = DefaultHasher::default();
                    crate::trigger_identity::hash_debug(&mut inner, meta.as_ref())
                        .expect("hash-only formatting is infallible");
                    let fp = inner.finish();
                    META_FP.with(|cache| {
                        let mut cache = cache.borrow_mut();
                        if cache.len() >= 2048 {
                            cache.retain(|_, (w, _)| w.strong_count() != 0);
                            if cache.len() >= 2048 {
                                cache.clear();
                            }
                        }
                        cache.insert(mkey, (Arc::downgrade(meta), fp));
                    });
                    fp
                });
                fp.hash(&mut h);
            }
            None => 0u8.hash(&mut h),
        }
        crate::trigger_identity::hash_debug(&mut h, &s.aura_attach_filter)
            .expect("hash-only formatting is infallible");
        hash_copiable_values(&s.copiable_values, &mut h);
        match &s.revealed_cast_definition {
            Some(def) => {
                1u8.hash(&mut h);
                let dkey = Arc::as_ptr(def) as usize;
                let fp = CARD_DEF_FP.with(|cache| {
                    cache.borrow().get(&dkey).and_then(|(w, fp)| {
                        w.upgrade().filter(|live| Arc::ptr_eq(live, def)).map(|_| *fp)
                    })
                }).unwrap_or_else(|| {
                    let mut inner = DefaultHasher::default();
                    crate::trigger_identity::hash_debug(&mut inner, def.as_ref())
                        .expect("hash-only formatting is infallible");
                    let fp = inner.finish();
                    CARD_DEF_FP.with(|cache| {
                        let mut cache = cache.borrow_mut();
                        if cache.len() >= 1024 {
                            cache.retain(|_, (w, _)| w.strong_count() != 0);
                            if cache.len() >= 1024 {
                                cache.clear();
                            }
                        }
                        cache.insert(dkey, (Arc::downgrade(def), fp));
                    });
                    fp
                });
                fp.hash(&mut h);
            }
            None => 0u8.hash(&mut h),
        }
        s.x_value.hash(&mut h);
        s.stack_cast.hash(&mut h);
        s.cast_order_this_turn.hash(&mut h);
        crate::trigger_identity::hash_debug(&mut h, &s.mana_spent_to_cast)
            .expect("hash-only formatting is infallible");
        s.caster_mana_spent_to_cast.hash(&mut h);
        crate::trigger_identity::hash_debug(&mut h, &s.mana_spent_on_x)
            .expect("hash-only formatting is infallible");
        crate::trigger_identity::hash_debug(&mut h, &s.optional_costs_paid)
            .expect("hash-only formatting is infallible");
        crate::trigger_identity::hash_debug(&mut h, &s.named_payment_outcomes)
            .expect("hash-only formatting is infallible");
        crate::trigger_identity::hash_debug(&mut h, &s.snow_mana_spent_to_cast)
            .expect("hash-only formatting is infallible");
        s.mana_sources_spent_to_cast.len().hash(&mut h);
        for src in &s.mana_sources_spent_to_cast {
            src.fingerprint().hash(&mut h);
        }
        hash_snapshot_map(&s.paid_optional_cost_objects, &mut h);
        s.counters.hash(&mut h);
        s.is_token.hash(&mut h);
        s.tapped.hash(&mut h);
        s.attacking.hash(&mut h);
        s.blocking.hash(&mut h);
        s.blocked_status.hash(&mut h);
        s.attacking_alone.hash(&mut h);
        s.blocking_alone.hash(&mut h);
        s.goaded.hash(&mut h);
        s.ring_bearer.hash(&mut h);
        s.flipped.hash(&mut h);
        s.face_down.hash(&mut h);
        s.transform_count.hash(&mut h);
        crate::trigger_identity::hash_debug(&mut h, &s.attached_to)
            .expect("hash-only formatting is infallible");
        s.attachments.hash(&mut h);
        s.all_nonlegendary_creature_names.hash(&mut h);
        s.attachment_snapshots.len().hash(&mut h);
        for att in &s.attachment_snapshots {
            att.fingerprint().hash(&mut h);
        }
        s.related_exiled_cards.len().hash(&mut h);
        for (k, vs) in &s.related_exiled_cards {
            k.hash(&mut h);
            vs.len().hash(&mut h);
            for rel in vs {
                rel.fingerprint().hash(&mut h);
            }
        }
        s.was_enchanted.hash(&mut h);
        s.is_monstrous.hash(&mut h);
        s.class_level.hash(&mut h);
        s.case_solved.hash(&mut h);
        s.is_prepared.hash(&mut h);
        s.is_commander.hash(&mut h);
        s.zone.hash(&mut h);
        s.noted_life_total.hash(&mut h);
        s.suspected.hash(&mut h);
        s.custom_statuses.hash(&mut h);
        s.named_action_history.hash(&mut h);
        s.text_addition_sources.hash(&mut h);
        hash_snapshot_map(&s.entry_action_objects, &mut h);
        match &s.cast_controlled_objects {
            Some(objs) => {
                1u8.hash(&mut h);
                objs.len().hash(&mut h);
                for o in objs.iter() {
                    o.fingerprint().hash(&mut h);
                }
            }
            None => 0u8.hash(&mut h),
        }
        s.saddled.hash(&mut h);
        s.discard_characteristics_undefined.hash(&mut h);
        let fp = h.finish();
        SNAP_FP.with(|cache| {
            let mut cache = cache.borrow_mut();
            if cache.len() >= 8192 {
                cache.retain(|_, (w, _)| w.strong_count() != 0);
                if cache.len() >= 8192 {
                    cache.clear();
                }
            }
            cache.insert(key, (Arc::downgrade(&self.0), fp));
        });
        fp
    }
}

// Preserve the original Debug and serde struct name for traces and saved games.
pub use fields::ObjectSnapshot as ObjectSnapshotFields;

mod fields {
    use super::*;

    #[derive(Debug, Clone, PartialEq)]
    #[cfg_attr(feature = "serialization", derive(serde::Serialize, serde::Deserialize))]
    pub struct ObjectSnapshot {
        /// Independent stack-object kind at capture time.
        #[cfg_attr(feature = "serialization", serde(default))]
        pub stack_kind: Option<crate::filter::StackObjectKind>,
        /// Noncopiable choices needed by abilities after this exact object leaves.
        pub chosen_subtype: Option<Subtype>,
        #[cfg_attr(feature = "serialization", serde(default))]
        pub chosen_card_type: Option<CardType>,
        #[cfg_attr(feature = "serialization", serde(skip))]
        pub numeric_choice_memory: Option<Arc<crate::source_numbers::NumberChoiceMemory>>,
        pub chosen_object: Option<Box<super::ObjectSnapshot>>,
        #[cfg_attr(feature = "serialization", serde(skip))]
        pub(crate) secret_chosen_subtype: Option<(PlayerId, Subtype)>,
        // === Identity ===
        /// The object's ID at the time of snapshot.
        pub object_id: ObjectId,
        /// The stable instance ID (persists across zone changes).
        pub stable_id: StableId,
        /// The type of game object (card, token, etc.).
        pub kind: ObjectKind,
        /// Reference to the original card definition (None for pure tokens).
        pub card: Option<CardId>,

        // === Ownership ===
        /// The controller at the moment of snapshot.
        pub controller: PlayerId,
        /// The owner.
        pub owner: PlayerId,

        // === Copiable characteristics ===
        /// The object's name.
        pub name: String,
        /// Earliest eligible paper set for the oracle identity represented by the
        /// current name, when registry metadata is available.
        pub first_printed_set_name: Option<String>,
        /// The mana cost (if any).
        pub mana_cost: Option<ManaCost>,
        /// Colors of the object.
        pub colors: ColorSet,
        /// Supertypes (Legendary, Basic, etc.).
        pub supertypes: Vec<Supertype>,
        /// Card types (Creature, Artifact, etc.).
        pub card_types: Vec<CardType>,
        /// Subtypes (Human, Equipment, Forest, etc.).
        pub subtypes: Vec<Subtype>,
        /// Oracle text / rules text.
        pub compiled_card_text: String,
        /// The printed line each entry of `abilities` reads as (see `Object::ability_labels`).
        pub ability_labels: Vec<String>,
        /// Optional reference to another face for flip/DFC style cards.
        pub other_face: Option<CardId>,
        /// Linked face name for on-demand compilation without a global registry preload.
        pub other_face_name: Option<String>,
        /// Layout semantics for linked-face cards.
        pub linked_face_layout: LinkedFaceLayout,
        /// Mana value from the linked face when it differs from `mana_cost`'s
        /// (split cards outside the stack, back-face-up transforming DFCs).
        pub linked_face_mana_value: Option<u32>,
        /// Base power (if creature).
        pub power: Option<i32>,
        /// Base toughness (if creature).
        pub toughness: Option<i32>,
        /// Base power value (for CDA evaluation).
        pub base_power: Option<i32>,
        /// Base toughness value (for CDA evaluation).
        pub base_toughness: Option<i32>,
        /// Loyalty (if planeswalker).
        pub loyalty: Option<u32>,
        /// Defense (if battle).
        pub defense: Option<u32>,
        #[cfg_attr(feature = "serialization", serde(default, skip_serializing_if = "std::ops::Not::not"))]
        pub has_casting_ability: bool,
        /// Abilities the object had. Not encoded (see the type docs).
        #[cfg_attr(feature = "serialization", serde(skip))]
        pub abilities: Arc<Vec<Ability>>,
        /// Exact historical acquisitions paired with abilities. Public claims
        /// intentionally omit this; a linked reader then requires native replay.
        #[cfg_attr(feature = "serialization", serde(skip))]
        pub ability_origins: Option<Arc<Vec<crate::continuous::AbilityOrigin>>>,
        /// Slot of the originating ability when this snapshot accompanies a queued trigger.
        #[cfg_attr(feature = "serialization", serde(skip))]
        pub(crate) queued_ability_slot: Option<usize>,
        /// Native source-owned vocabulary; excluded from public claims and copiable characteristics.
        #[cfg_attr(feature = "serialization", serde(skip))]
        pub(crate) source_definition_metadata: Option<Arc<crate::object::SourceDefinitionMetadata>>,
        /// For Auras: what this object can enchant.
        pub aura_attach_filter: Option<AuraAttachmentFilter>,
        /// Frozen layer-1 copiable values at the instant this snapshot was made.
        pub copiable_values: CopiableValues,
        /// Complete native cast definition captured for a revealed-card copy.
        /// Public claim snapshots are not executable recovery checkpoints.
        #[cfg_attr(feature = "serialization", serde(skip))]
        pub revealed_cast_definition: Option<Arc<crate::cards::CardDefinition>>,
        /// For sagas: maximum chapter number.
        /// X value chosen when this object was cast (if any).
        pub x_value: Option<u32>,
        /// Who cast this spell and from where, retained across control and zone changes.
        #[cfg_attr(feature = "serialization", serde(default, skip_serializing_if = "Option::is_none"))]
        pub stack_cast: Option<(PlayerId, Zone)>,
        /// 1-based cast index for this spell cast during the current turn, if this snapshot
        /// represents a spell that was cast this turn.
        pub cast_order_this_turn: Option<u32>,
        /// Mana spent to cast this object when it was a spell on the stack.
        pub mana_spent_to_cast: ManaPool,
        /// Actual mana spent by the caster, excluding Assist payments by others.
        #[cfg_attr(feature = "serialization", serde(default))]
        pub caster_mana_spent_to_cast: Option<u32>,
        #[cfg_attr(feature = "serialization", serde(default, skip_serializing_if = "Option::is_none"))]
        pub mana_spent_on_x: Option<crate::mana::XManaAllocation>,
        /// Optional costs paid for this cast, retained for historical spell filters.
        pub optional_costs_paid: crate::cost::OptionalCostsPaid,
        #[cfg_attr(feature="serialization",serde(default))]
        pub named_payment_outcomes:Vec<crate::object::NamedPaymentOutcomeReceipt>,
        pub snow_mana_spent_to_cast: ManaPool,
        /// Last-known snapshots of the sources that produced mana spent to cast
        /// this object. This remains available after the spell leaves the stack
        /// so first-matching-spell predicates can inspect earlier casts.
        pub mana_sources_spent_to_cast: Vec<super::ObjectSnapshot>,
        /// Noncopiable completed optional-payment objects, frozen with the source.
        #[cfg_attr(feature="serialization",serde(default,skip_serializing_if="std::collections::HashMap::is_empty"))]
        pub paid_optional_cost_objects: std::collections::HashMap<crate::tag::TagKey,Vec<super::ObjectSnapshot>>,

        // === Non-copiable state ===
        /// Counters on the object.
        #[cfg_attr(feature = "serialization", serde(with = "counter_pairs"))]
        pub counters: std::collections::BTreeMap<CounterType, u32>,
        /// Whether this was a token.
        pub is_token: bool,
        /// Whether the object was tapped.
        pub tapped: bool,
        /// Whether the object was attacking.
        pub attacking: bool,
        /// Whether the object was blocking.
        #[cfg_attr(feature = "serialization", serde(default))]
        pub blocking: bool,
        /// The attacker's blocked/unblocked status at capture (CR 509.1h).
        #[cfg_attr(feature = "serialization", serde(default, skip_serializing_if = "Option::is_none"))]
        pub blocked_status: Option<bool>,
        /// Whether this was the only creature attacking in its combat (CR 506.5).
        #[cfg_attr(feature = "serialization", serde(default))]
        pub attacking_alone: bool,
        /// Whether the object was blocking while no other creature was
        /// ("blocking alone", CR 506.5).
        #[cfg_attr(feature = "serialization", serde(default))]
        pub blocking_alone: bool,
        /// Last-known goad designation for a snapshot with calculated state.
        /// Raw snapshots leave this unset rather than recursively calculating layers.
        pub goaded: Option<bool>,
        /// Historical designation, separate from which permanent is the bearer now.
        /// Older/public snapshots may lack this evidence. Never assume false.
        #[cfg_attr(feature = "serialization", serde(default))]
        pub ring_bearer: Option<bool>,
        /// Whether the object was flipped.
        pub flipped: bool,
        /// Whether the object was face-down.
        pub face_down: bool,
        /// How many times the permanent had transformed in its current battlefield life.
        pub transform_count: u64,
        /// What the object was attached to (for Auras/Equipment).
        pub attached_to: Option<AttachmentTarget>,
        /// What was attached to the object.
        pub attachments: Vec<ObjectId>,
        /// The names this object actually had at capture time (CR 608.2h, 612.7).
        #[cfg_attr(feature = "serialization", serde(default))]
        pub all_nonlegendary_creature_names: bool,
        /// One level of attachment characteristics captured for last-known counts.
        /// Nested snapshots do not recursively capture their own attachments.
        pub attachment_snapshots: Vec<super::ObjectSnapshot>,
        /// A host's actual related cards at capture. Exiled children cannot be
        /// battlefield hosts, so this does not recursively traverse a relation graph.
        #[cfg_attr(feature = "serialization", serde(default))]
        pub related_exiled_cards: std::collections::BTreeMap<String, Vec<super::ObjectSnapshot>>,
        /// Whether the object had any Auras attached.
        pub was_enchanted: bool,
        /// Whether the permanent was monstrous.
        pub is_monstrous: bool,
        /// Class levels are designations and disappear on a zone change.
        #[cfg_attr(feature = "serialization", serde(default))]
        pub class_level: u32,
        /// Whether the permanent was a solved Case (CR 719.2).
        #[cfg_attr(feature = "serialization", serde(default))]
        pub case_solved: bool,
        /// Whether the permanent was prepared.
        pub is_prepared: bool,
        /// Whether this object is a commander.
        pub is_commander: bool,
        /// The zone the object was in.
        pub zone: Zone,
        /// Last life total actually noted for this exact incarnation. This is
        /// noncopiable information available to already-pending abilities.
        #[cfg_attr(feature = "serialization", serde(default))]
        pub noted_life_total: Option<i32>,
        /// Suspected designation of this exact incarnation when captured.
        /// Missing evidence in older/public snapshots is not an unsuspicious result.
        #[cfg_attr(feature = "serialization", serde(default))]
        pub suspected: Option<bool>,
        #[cfg_attr(feature = "serialization", serde(default))]
        pub custom_statuses: Vec<String>,
        #[cfg_attr(feature="serialization",serde(default,skip_serializing_if="Option::is_none"))]
        pub named_action_history: Option<std::collections::BTreeMap<String,(u32,u32,u32)>>,
        #[cfg_attr(feature = "serialization", serde(default))]
        pub text_addition_sources: Vec<StableId>,
        /// Frozen original action recipients from this incarnation's entry program.
        #[cfg_attr(feature="serialization",serde(default,skip_serializing_if="std::collections::HashMap::is_empty"))]
        pub entry_action_objects: std::collections::HashMap<crate::tag::TagKey,Vec<super::ObjectSnapshot>>,
        /// Native evidence of battlefield characteristics at the end of this
        /// incarnation's cast, retained for pending abilities.
        #[cfg_attr(feature = "serialization", serde(skip))]
        pub cast_controlled_objects: Option<Arc<[super::ObjectSnapshot]>>,
        /// Exact incarnation's saddle designation. Missing historical/public
        /// evidence is unknown, never an unsaddled receipt.
        #[cfg_attr(feature = "serialization", serde(default))]
        pub saddled: Option<bool>,
        /// CR 701.9c applies only to observations of this discard.
        #[cfg_attr(feature = "serialization", serde(default, skip_serializing_if = "std::ops::Not::not"))]
        pub discard_characteristics_undefined: bool,
    }
}

/// Counters encoded as `(kind, count)` pairs: a named counter kind is not a
/// valid JSON map key.
#[cfg(feature = "serialization")]
mod counter_pairs {
    use super::CounterType;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::collections::BTreeMap;

    pub(super) fn serialize<S: Serializer>(
        counters: &BTreeMap<CounterType, u32>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        counters
            .iter()
            .map(|(kind, count)| (*kind, *count))
            .collect::<Vec<_>>()
            .serialize(serializer)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<BTreeMap<CounterType, u32>, D::Error> {
        Ok(Vec::<(CounterType, u32)>::deserialize(deserializer)?
            .into_iter()
            .collect())
    }
}

/// One distinct value of a [`ironsmith_core::DistinctCharacteristic`]: the
/// thing a "<characteristic> among ..." aggregate counts once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DistinctCharacteristicKey {
    Color(crate::color::Color),
    Number(i64),
    CardType(CardType),
    Subtype(Subtype),
}

/// The distinct values `characteristic` takes on one object, given that
/// object's (current or last-known) characteristics.
pub fn distinct_characteristic_keys(
    characteristic: ironsmith_core::DistinctCharacteristic,
    card_types: &[CardType],
    subtypes: &[Subtype],
    colors: ColorSet,
    mana_value: u32,
    power: Option<i32>,
) -> Vec<DistinctCharacteristicKey> {
    use ironsmith_core::DistinctCharacteristic as C;
    match characteristic {
        C::Colors => crate::color::Color::ALL
            .into_iter()
            .filter(|color| colors.contains(*color))
            .map(DistinctCharacteristicKey::Color)
            .collect(),
        C::ManaValues => vec![DistinctCharacteristicKey::Number(i64::from(mana_value))],
        C::Powers => power
            .map(|power| DistinctCharacteristicKey::Number(i64::from(power)))
            .into_iter()
            .collect(),
        C::PermanentTypes => card_types
            .iter()
            .copied()
            .filter(|card_type| card_type.is_permanent_type())
            .map(DistinctCharacteristicKey::CardType)
            .collect(),
        C::BasicLandTypes => subtypes
            .iter()
            .copied()
            .filter(|subtype| subtype.is_basic_land_type())
            .map(DistinctCharacteristicKey::Subtype)
            .collect(),
        C::Subtypes(family) => subtypes
            .iter()
            .copied()
            .filter(|subtype| family.is_none_or(|family| family.contains(*subtype)))
            .map(DistinctCharacteristicKey::Subtype)
            .collect(),
    }
}

impl ObjectSnapshot {
    /// Recover owned fields, copying them only if another handle still exists.
    pub fn into_fields(self) -> ObjectSnapshotFields {
        Arc::unwrap_or_clone(self.0)
    }

    pub(crate) fn for_queued_ability(mut self, slot: usize) -> Self {
        self.queued_ability_slot = Some(slot);
        self
    }

    pub(crate) fn queued_ability_origin(&self) -> Option<&crate::continuous::AbilityOrigin> {
        self.ability_origins.as_ref()?.get(self.queued_ability_slot?)
    }

    /// The distinct values `characteristic` takes on this last-known object.
    pub fn distinct_characteristic_keys(
        &self,
        characteristic: ironsmith_core::DistinctCharacteristic,
    ) -> Vec<DistinctCharacteristicKey> {
        if self.discard_characteristics_undefined {
            return Vec::new();
        }
        distinct_characteristic_keys(
            characteristic,
            &self.card_types,
            &self.subtypes,
            self.colors,
            self.mana_value(),
            self.power,
        )
    }
}

impl ObjectSnapshot {
    /// Capture immutable characteristics before an instruction changes identity or state.
    pub fn from_object_id(game: &crate::game_state::GameState, id: ObjectId) -> Option<Self> {
        Self::try_from_object_id(game, id)
            .inspect_err(|error| game.record_token_resource_failure(error))
            .ok()
            .flatten()
    }

    /// Capture the exact current incarnation, propagating incomplete evidence.
    pub fn try_from_object_id(
        game: &crate::game_state::GameState,
        id: ObjectId,
    ) -> Result<Option<Self>, crate::effects::ExecutionError> {
        game.object(id)
            .map(|object| Self::try_from_object_with_calculated_characteristics(object, game))
            .transpose()
    }

    /// Outcome memory is the complete immutable observation, without reduction.
    pub fn from_snapshot(snapshot: &Self) -> Self {
        snapshot.clone()
    }

    /// A historical receipt is authoritative even after its incarnation changes.
    pub fn to_snapshot(&self, _game: &crate::game_state::GameState) -> Self {
        self.clone()
    }

    /// Kept for existing outcome readers; neither live state nor a fallback may
    /// enrich a captured receipt with facts from a different observation.
    pub fn to_snapshot_with_fallback(
        &self,
        _game: &crate::game_state::GameState,
        _fallback: Option<&Self>,
    ) -> Self {
        self.clone()
    }

    /// Retain the identity of a completed discard even when CR 701.9c makes its characteristics undefined.
    pub(crate) fn for_discard(self, verifiable: bool) -> Self {
        if verifiable {
            return self;
        }
        let mut snapshot = Self::public_placeholder(
            self.object_id,
            self.stable_id,
            self.owner,
            self.controller,
            self.zone,
        );
        snapshot.discard_characteristics_undefined = true;
        snapshot
    }

    /// A snapshot carrying only what every peer knows about an object whose
    /// identity is hidden from some player: its identity, ownership, zone
    /// and public status. Every characteristic is left empty, exactly as a
    /// peer holding a hidden-card placeholder would see it.
    pub fn public_placeholder(
        object_id: ObjectId,
        stable_id: StableId,
        owner: PlayerId,
        controller: PlayerId,
        zone: Zone,
    ) -> Self {
        Self::from(ObjectSnapshotFields {
            discard_characteristics_undefined: false,
            stack_kind: None,
            chosen_subtype: None,
            chosen_card_type: None,
            numeric_choice_memory: None,
            chosen_object: None,
            secret_chosen_subtype: None,
            object_id,
            stable_id,
            kind: ObjectKind::Card,
            card: None,
            controller,
            owner,
            name: String::new(),
            first_printed_set_name: None,
            mana_cost: None,
            colors: ColorSet::default(),
            supertypes: Vec::new(),
            card_types: Vec::new(),
            subtypes: Vec::new(),
            compiled_card_text: String::new(),
            ability_labels: Vec::new(),
            other_face: None,
            other_face_name: None,
            linked_face_layout: LinkedFaceLayout::default(),
            linked_face_mana_value: None,
            power: None,
            toughness: None,
            base_power: None,
            base_toughness: None,
            loyalty: None,
            defense: None,
            has_casting_ability: false,
            abilities: Arc::new(Vec::new()),
            queued_ability_slot: None,
            ability_origins: None,
            source_definition_metadata: None,
            aura_attach_filter: None,
            copiable_values: CopiableValues::default(),
            revealed_cast_definition: None,
            x_value: None,
            stack_cast: None,
            cast_order_this_turn: None,
            mana_spent_to_cast: ManaPool::default(),
            caster_mana_spent_to_cast: None,
            mana_spent_on_x: None,
            optional_costs_paid: crate::cost::OptionalCostsPaid::default(),
            named_payment_outcomes:Vec::new(),
            snow_mana_spent_to_cast: ManaPool::default(),
            mana_sources_spent_to_cast: Vec::new(),
            paid_optional_cost_objects: Default::default(),
            counters: std::collections::BTreeMap::new(),
            is_token: false,
            tapped: false,
            attacking: false,
            blocking: false,
            attacking_alone: false,
            blocking_alone: false,
            blocked_status: None,
            goaded: None,
            suspected: None,
            custom_statuses: Vec::new(),
            named_action_history: None,
            text_addition_sources: Vec::new(),
        entry_action_objects: Default::default(),
        cast_controlled_objects: None,
            ring_bearer: None,
            flipped: false,
            face_down: false,
            transform_count: 0,
            attached_to: None,
            attachments: Vec::new(),
            all_nonlegendary_creature_names: false,
            attachment_snapshots: Vec::new(),
            related_exiled_cards: Default::default(),
            was_enchanted: false,
            is_monstrous: false,
            class_level: 1,
            case_solved: false,
            is_prepared: false,
            is_commander: false,
            zone,
            noted_life_total: None,
            saddled: None,
        })
    }

    /// Whether this snapshot (and every nested snapshot) is in the public
    /// claim form recorded by the hidden-claim ledger: no compiled abilities,
    /// no secretly chosen subtype, and no card-definition ids (`card`,
    /// `other_face`: allocated per engine in load order, so they differ
    /// between peers; names carry the identity instead). Only such snapshots
    /// have a lossless, engine-independent serde encoding.
    pub fn is_public_claim_form(&self) -> bool {
        self.paid_optional_cost_objects.values().flatten().all(ObjectSnapshot::is_public_claim_form)
            && self.card.is_none()
            && self.other_face.is_none()
            && self.abilities.is_empty()
            && self.ability_origins.is_none()
            && self.source_definition_metadata.is_none()
            && self.numeric_choice_memory.is_none()
            && self.copiable_values.definition_dependencies.is_none()
            && self.copiable_values.abilities.is_empty()
            && !self.copiable_values.spell_effect.has_program()
            && self.revealed_cast_definition.is_none()
            && self.secret_chosen_subtype.is_none()
            && self
                .chosen_object
                .as_deref()
                .is_none_or(ObjectSnapshot::is_public_claim_form)
            && self
                .mana_sources_spent_to_cast
                .iter()
                .all(ObjectSnapshot::is_public_claim_form)
            && self
                .attachment_snapshots
                .iter()
                .all(ObjectSnapshot::is_public_claim_form)
            && self.related_exiled_cards.values().flatten().all(ObjectSnapshot::is_public_claim_form)
    }

    /// Drop what the public claim form cannot carry (see
    /// [`ObjectSnapshot::is_public_claim_form`]) from this snapshot itself;
    /// callers canonicalize nested snapshots.
    pub(crate) fn strip_to_public_claim_form(&mut self) {
        self.card = None;
        self.other_face = None;
        self.abilities = Arc::new(Vec::new());
        self.ability_origins = None;
        self.source_definition_metadata = None;
        self.numeric_choice_memory = None;
        self.copiable_values.definition_dependencies = None;
        self.copiable_values.abilities = Arc::new(Vec::new());
        self.copiable_values.spell_effect = SpellProgramState::Unavailable;
        self.revealed_cast_definition = None;
        self.secret_chosen_subtype = None;
    }
}

impl ObjectSnapshot {
    /// The other half's name when this was a split card outside the stack
    /// and battlefield, which then also had that name (CR 709.4a).
    pub fn split_other_half_name(&self) -> Option<&str> {
        if self.linked_face_layout == crate::card::LinkedFaceLayout::Split
            && !matches!(self.zone, Zone::Stack | Zone::Battlefield)
        {
            self.other_face_name.as_deref()
        } else {
            None
        }
    }

    /// Create a snapshot from an object with game state access.
    ///
    /// Captures all relevant characteristics at the current moment.
    /// Game state is required to access battlefield state like tapped, flipped, etc.
    pub fn from_object(obj: &Object, game: &crate::game_state::GameState) -> Self {
        Self::capture_fields(obj, game, None, None)
    }

    fn capture_fields(
        obj: &Object,
        game: &crate::game_state::GameState,
        copiable_values: Option<CopiableValues>,
        calculated: Option<&CalculatedCharacteristics>,
    ) -> Self {
        crate::perf::work(crate::perf::Work::SnapshotBuild);
        // Freeze the final ability list directly. Expanding the printed
        // list first would immediately discard it on a calculated capture.
        let (abilities, ability_origins) = if let Some(chars) = calculated {
            let origins = chars.abilities.shared_slot_origins().unwrap_or_else(|| {
                Arc::new((0..chars.abilities.len())
                    .map(|slot| chars.abilities.origin(slot).expect("calculated origin").clone())
                    .collect())
            });
            (chars.abilities.shared(), Some(origins))
        } else {
            let mut list = crate::continuous::CalculatedAbilities::from(obj.abilities.clone());
            list.expand_color_variants(obj.colors());
            list.bind_host(obj.id);
            (list.shared(), list.shared_slot_origins())
        };
        let controller = game.controller_of(obj);
        let was_enchanted = obj.attachments.iter().any(|&attachment_id| {
            !game.is_phased_out(attachment_id)
                && game.object(attachment_id).is_some_and(|attachment| {
                    attachment.card_types.contains(&CardType::Enchantment)
                        && attachment.subtypes.contains(&Subtype::Aura)
                })
        });
        let combat_role_lookback = game.simultaneous_combat_role_lookback(obj.id);
        Self::from(ObjectSnapshotFields {
            discard_characteristics_undefined: false,
            stack_kind: if obj.zone == Zone::Stack {
                Some(crate::filter::StackObjectKind::Spell)
            } else {
                None
            },
            // Identity
            object_id: obj.id,
            stable_id: obj.stable_id,
            kind: obj.kind,
            card: obj.card,

            // Ownership
            controller: calculated.map_or(controller, |chars| chars.controller),
            owner: obj.owner,

            // Copiable characteristics
            name: calculated.map_or_else(|| obj.name.to_string(), |c| c.name.to_string()),
            first_printed_set_name: obj.first_printed_set_name.as_ref()
                .filter(|_| calculated.is_none_or(|c| c.name.as_str() == obj.name.as_ref()))
                .map(|set_name| set_name.to_owned_string()),
            mana_cost: calculated.map_or_else(|| obj.mana_cost_owned(), |c| c.mana_cost.as_deref().cloned()),
            colors: calculated.map_or_else(|| obj.colors(), |c| c.colors),
            // CR 709.4: a split card outside the stack/battlefield has both
            // halves' types.
            supertypes: calculated.map_or_else(|| obj.zone_supertypes().to_vec(), |c| c.supertypes.to_vec()),
            card_types: calculated.map_or_else(|| obj.zone_card_types().to_vec(), |c| c.card_types.to_vec()),
            subtypes: calculated.map_or_else(|| obj.zone_subtypes().to_vec(), |c| c.subtypes.to_vec()),
            compiled_card_text: calculated.map_or_else(
                || obj.compiled_card_text.to_string(), |c| c.compiled_card_text.to_string()),
            ability_labels: calculated.map_or_else(|| obj.ability_labels.to_vec(), |c| c.ability_labels.to_vec()),
            other_face: obj.other_face,
            other_face_name: match calculated {
                Some(c) if obj.linked_face_layout == LinkedFaceLayout::Split => c.alternate_name().map(str::to_string),
                _ => obj.other_face_name.as_ref().map(|name| name.to_owned_string()),
            },
            linked_face_layout: obj.linked_face_layout,
            linked_face_mana_value: calculated.map_or_else(
                || obj.linked_face_mana_value(), |c| c.linked_face_mana_value),
            power: calculated.map_or_else(|| obj.power(), |c| c.power),
            toughness: calculated.map_or_else(|| obj.toughness(), |c| c.toughness),
            base_power: calculated.map_or_else(
                || obj.base_power.as_ref().map(|p| p.base_value()), |c| c.base_power),
            base_toughness: calculated.map_or_else(
                || obj.base_toughness.as_ref().map(|t| t.base_value()), |c| c.base_toughness),
            loyalty: calculated.map_or_else(|| obj.loyalty(), |c| c.loyalty),
            defense: calculated.map_or(obj.base_defense, |c| c.defense),
            has_casting_ability: calculated.map_or_else(
                || obj.has_intrinsic_casting_ability(), |c| c.has_casting_ability(obj)),
            abilities,
            queued_ability_slot: None,
            ability_origins,
            source_definition_metadata: Some(obj.source_definition_metadata.clone()),
            aura_attach_filter: calculated.map_or_else(
                || obj.aura_attach_filter_owned(), |c| c.aura_attach_filter.clone()),
            chosen_subtype: game.chosen_subtype(obj.id),
            chosen_card_type: game.chosen_card_type(obj.id),
            numeric_choice_memory: Some(game.shared_numeric_choice_memory(obj.id)),
            chosen_object: game.chosen_object(obj.id).cloned().map(Box::new),
            secret_chosen_subtype: game.secret_subtype_snapshot(obj.id),
            copiable_values: copiable_values.unwrap_or_else(|| CopiableValues::from_object_with_linked_face(obj, game)),
            revealed_cast_definition: None,
            x_value: obj.x_value,
            stack_cast: game.stack_cast(obj),
            cast_order_this_turn: game.turn_store.turn_history.spell_cast_order(obj.id),
            mana_spent_to_cast: obj.mana_spent_to_cast.clone(),
            caster_mana_spent_to_cast: obj.caster_mana_spent_to_cast,
            mana_spent_on_x: obj.mana_spent_on_x,
            optional_costs_paid: obj.optional_costs_paid.clone(),
            named_payment_outcomes:obj.named_payment_outcomes.clone(),
            snow_mana_spent_to_cast: obj.snow_mana_spent_to_cast.clone(),
            paid_optional_cost_objects: obj.cast_tagged_objects.iter()
                .filter(|(tag,_)|tag.as_str().starts_with("__additional_cost_tap:")||tag.as_str().starts_with("__additional_cost_tap_instance:"))
                .map(|(tag,objects)|(tag.clone(),objects.clone())).collect(),
            mana_sources_spent_to_cast: obj
                .cast_tagged_objects
                .get(ironsmith_core::MANA_SOURCES_SPENT_TO_CAST_TAG)
                .cloned()
                .unwrap_or_default(),

            // Non-copiable state (from game state extension maps)
            counters: obj.counters.counts().clone(),
            is_token: obj.kind == ObjectKind::Token,
            tapped: game.is_tapped_for_capture(obj.id),
            // While a simultaneous move is pinned, a departing combatant's
            // LKI uses the combat state from before the move (CR 603.10a):
            // an earlier departure in the same move can't make it "alone".
            attacking: combat_role_lookback.map_or_else(
                || {
                    game.combat_lanes().any(|combat| crate::combat_state::is_attacking(combat, obj.id))
                },
                |role| role.attacking,
            ),
            blocking: combat_role_lookback.map_or_else(
                || {
                    game.combat_lanes().any(|combat| crate::combat_state::is_blocking(combat, obj.id))
                },
                |role| role.blocking,
            ),
            blocked_status: combat_role_lookback.map_or_else(
                || game.combat_lanes().find_map(|combat| crate::combat_state::blocked_status(combat, obj.id)),
                |role| role.blocked_status,
            ),
            attacking_alone: combat_role_lookback.map_or_else(
                || crate::combat_state::is_attacking_alone(game, obj.id),
                |role| role.attacking_alone,
            ),
            blocking_alone: combat_role_lookback.map_or_else(
                || crate::combat_state::is_blocking_alone(game, obj.id),
                |role| role.blocking_alone,
            ),
            goaded: None,
            suspected: Some(obj.zone == Zone::Battlefield && game.is_suspected(obj.id)),
            custom_statuses: game.custom_status_names(obj.id),
            named_action_history: Some(game.named_action_history(obj.id)),
            text_addition_sources: obj.splice_cast_state.as_ref().map(|state|state.text_sources.clone()).unwrap_or_default(),
            entry_action_objects: obj.cast_tagged_objects.iter().filter(|(tag,_)|tag.as_str().starts_with("__entry_action_")).map(|(tag,objects)|(tag.clone(),objects.clone())).collect(),
            cast_controlled_objects: obj.cast_tagged_objects
                .get(ironsmith_core::CAST_CONTROLLED_OBJECTS_TAG)
                .map(|snapshots| Arc::from(snapshots.as_slice())),
            ring_bearer: Some(obj.zone == Zone::Battlefield && game.player(controller).is_some_and(|player| player.ring_bearer == Some(obj.id))),
            flipped: game.is_flipped(obj.id),
            face_down: game.is_face_down(obj.id),
            transform_count: game.transform_count(obj.id),
            attached_to: obj.attached_to,
            attachments: obj.attachments.clone(),
            all_nonlegendary_creature_names: calculated.map_or_else(
                || crate::filter::raw_grants_creature_names(obj.id, &obj.attachments, game),
                |c| crate::filter::grants_creature_names(&obj.attachments, c.name_set_timestamp(), game)),
            attachment_snapshots: Vec::new(),
            related_exiled_cards: if obj.zone == Zone::Battlefield {
                game.related_exile_relationship_names(obj.id).into_iter().map(|name| {
                    let cards=game.related_exiled_cards(&name,obj.id).into_iter().filter_map(|id|game.object(id))
                        .map(|card|Self::from_object(card,game)).collect();
                    (name,cards)
                }).collect()
            } else { Default::default() },
            was_enchanted,
            is_monstrous: game.is_monstrous(obj.id),
            class_level: game.class_level(obj.id),
            case_solved: game.is_case_solved(obj.id),
            is_prepared: game.is_prepared(obj.id),
            is_commander: game.is_commander(obj.id),
            zone: obj.zone,
            noted_life_total: game.noted_life_total_for_source(obj.id),
            saddled: Some(game.is_saddled(obj.id)),
        })
    }

    /// Create a snapshot from an object with enchantment check.
    ///
    /// This version checks if any of the object's attachments are Auras.
    pub fn from_object_with_enchantment_check(
        obj: &Object,
        game: &crate::game_state::GameState,
    ) -> Self {
        let mut snapshot = Self::from_object(obj, game);

        // Check if any attachment is an Aura
        snapshot.was_enchanted = obj.attachments.iter().any(|&attachment_id| {
            !game.is_phased_out(attachment_id) && game.object(attachment_id)
                .map(|att| {
                    att.card_types.contains(&CardType::Enchantment)
                        && att.subtypes.contains(&Subtype::Aura)
                })
                .unwrap_or(false)
        });

        snapshot
    }

    /// Create a snapshot from an object with calculated characteristics.
    ///
    /// Per MTG Rule 400.7h and Rule 704.7, when capturing last known information (LKI),
    /// the snapshot should reflect the object's characteristics including all applicable
    /// continuous effects that were active at the time.
    ///
    /// This method should be used when capturing LKI for:
    /// - Creatures dying as state-based actions (Rule 704.7)
    /// - Objects leaving zones where LKI is needed for triggers
    /// - Any situation where the "true" characteristics matter
    ///
    /// # Arguments
    /// * `obj` - The object to snapshot
    /// * `game` - The game state (needed to compute continuous effects)
    ///
    /// # Returns
    /// A snapshot with complete current characteristics. Legacy callers must
    /// establish that capture is complete; production mutation owners should
    /// use the checked variant to propagate failure through their transaction.
    pub fn from_object_with_calculated_characteristics(
        obj: &Object,
        game: &crate::game_state::GameState,
    ) -> Self {
        Self::try_from_object_with_calculated_characteristics(obj, game)
            .expect("legacy snapshot caller requires complete characteristic evidence")
    }

    /// Checked capture for production owners. An incomplete calculation is
    /// never converted into a snapshot with provisional power or toughness.
    pub fn try_from_object_with_calculated_characteristics(
        obj: &Object,
        game: &crate::game_state::GameState,
    ) -> Result<Self, crate::effects::ExecutionError> {
        let effects = game.try_all_continuous_effects_arc()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
        Self::try_from_object_with_calculated_characteristics_and_effects(obj, game, &effects)
    }

    /// Adapter for legacy Option/void capture owners inside an execution
    /// transaction. The owning root must inspect its incomplete-execution
    /// latch before committing. No snapshot is returned on failure.
    pub(crate) fn capture_for_execution(
        obj: &Object,
        game: &crate::game_state::GameState,
    ) -> Option<Self> {
        Self::try_from_object_with_calculated_characteristics(obj, game)
            .inspect_err(|error| game.record_token_resource_failure(error)).ok()
    }

    pub fn from_object_with_calculated_characteristics_and_effects(
        obj: &Object,
        game: &crate::game_state::GameState,
        effects: &[ContinuousEffect],
    ) -> Self {
        Self::try_from_object_with_calculated_characteristics_and_effects(obj, game, effects)
            .expect("legacy snapshot caller requires complete characteristic evidence")
    }

    pub fn try_from_object_with_calculated_characteristics_and_effects(
        obj: &Object,
        game: &crate::game_state::GameState,
        effects: &[ContinuousEffect],
    ) -> Result<Self, crate::effects::ExecutionError> {
        let calculated = game.calculated_characteristics_arc_for_capture(obj.id, effects);
        Self::try_from_object_with_known_characteristics_and_effects(
            obj, game, calculated.as_deref(), effects,
        )
    }

    pub fn from_object_with_known_characteristics(
        obj: &Object,
        game: &crate::game_state::GameState,
        calculated: Option<&CalculatedCharacteristics>,
    ) -> Self {
        Self::try_from_object_with_known_characteristics(obj, game, calculated)
            .expect("legacy snapshot caller requires complete characteristic evidence")
    }

    /// Capture a previously calculated frame from this same immutable instant.
    /// Missing characteristics are unavailable evidence, not printed defaults.
    pub fn try_from_object_with_known_characteristics(
        obj: &Object,
        game: &crate::game_state::GameState,
        calculated: Option<&CalculatedCharacteristics>,
    ) -> Result<Self, crate::effects::ExecutionError> {
        let effects = game.try_all_continuous_effects_arc()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
        Self::try_from_object_with_known_characteristics_and_effects(obj, game, calculated, &effects)
    }

    fn check_capture(
        object: ObjectId,
        calculated: Option<&CalculatedCharacteristics>,
    ) -> Result<(), crate::effects::ExecutionError> {
        let calculated = calculated.ok_or(
            crate::static_ability_processor::StaticEffectDiscoveryError::UnavailableCharacteristics { object },
        ).map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
        calculated.validate_numeric_range()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)
    }

    /// An unobserved member of a tap batch can still fail capture. For
    /// plain objects the only fallible step is checking characteristics.
    /// Preserve the full capture for linked cards and attachment frames.
    pub(crate) fn check_unretained_capture(
        obj: &Object,
        game: &crate::game_state::GameState,
        effects: &[ContinuousEffect],
    ) -> Result<(), crate::effects::ExecutionError> {
        let calculated = game.calculated_characteristics_arc_for_capture(obj.id, effects);
        if !obj.attachments.is_empty()
            || !game.related_exile_relationship_names(obj.id).is_empty()
            || !effects.is_empty()
        {
            Self::try_from_object_with_known_characteristics_and_effects(
                obj, game, calculated.as_deref(), effects,
            )?;
            return Ok(());
        }
        Self::check_capture(obj.id, calculated.as_deref())
    }

    pub(crate) fn try_from_object_with_known_characteristics_and_effects(
        obj: &Object,
        game: &crate::game_state::GameState,
        calculated: Option<&CalculatedCharacteristics>,
        effects: &[ContinuousEffect],
    ) -> Result<Self, crate::effects::ExecutionError> {
        Self::check_capture(obj.id, calculated)?;
        let copiable_values = crate::continuous::copiable_values_with_effects(
            obj.id, game.objects_map(), effects, &game.battlefield, game.commander_objects(), game,
        );
        let mut snapshot = Self::capture_fields(obj, game, copiable_values, calculated);
        snapshot.goaded = Some(obj.zone == Zone::Battlefield && game.is_goaded(obj.id));
        if !obj.attachments.is_empty() {
            // Phased-out attachments are absent at capture (CR 702.26b).
            snapshot.attachments.retain(|id| !game.is_phased_out(*id));
            let mut attachments = Vec::new();
            for id in &snapshot.attachments {
                let Some(attachment) = game.object(*id) else { continue; };
                let calculated = game.calculated_characteristics_with_effects(attachment.id, effects);
                Self::check_capture(attachment.id, calculated.as_ref())?;
                attachments.push(Self::capture_fields(attachment, game, None, calculated.as_ref()));
            }
            snapshot.attachment_snapshots = attachments;
            snapshot.was_enchanted = snapshot.attachment_snapshots.iter().any(|attachment|
                attachment.card_types.contains(&CardType::Enchantment)
                    && attachment.subtypes.contains(&Subtype::Aura));
        }
        for cards in snapshot.related_exiled_cards.values_mut() {
            for card in cards {
                if let Some(object)=game.object(card.object_id) {
                    let calculated=game.calculated_characteristics_with_effects(object.id,effects);
                    Self::check_capture(object.id, calculated.as_ref())?;
                    *card = Self::capture_fields(object, game, None, calculated.as_ref());
                }
            }
        }
        Ok(snapshot)
    }

    // === Type checks ===

    /// Check if this object was a creature.
    pub fn is_creature(&self) -> bool {
        self.card_types.contains(&CardType::Creature)
    }

    /// Check if this object was a land.
    pub fn is_land(&self) -> bool {
        self.card_types.contains(&CardType::Land)
    }

    /// Check if this object was an artifact.
    pub fn is_artifact(&self) -> bool {
        self.card_types.contains(&CardType::Artifact)
    }

    /// Check if this object was an enchantment.
    pub fn is_enchantment(&self) -> bool {
        self.card_types.contains(&CardType::Enchantment)
    }

    /// Check if this object was a planeswalker.
    pub fn is_planeswalker(&self) -> bool {
        self.card_types.contains(&CardType::Planeswalker)
    }

    /// Check if this object had a specific card type.
    pub fn has_card_type(&self, card_type: CardType) -> bool {
        self.card_types.contains(&card_type)
    }

    /// Check if this object had a specific subtype.
    pub fn has_subtype(&self, subtype: &Subtype) -> bool {
        self.subtypes.contains(subtype)
    }

    /// Check if this object had a specific supertype.
    pub fn has_supertype(&self, supertype: &Supertype) -> bool {
        self.supertypes.contains(supertype)
    }

    /// Check if this object was legendary.
    pub fn is_legendary(&self) -> bool {
        self.supertypes.contains(&Supertype::Legendary)
    }

    // === Ability checks ===

    /// Check if this object had a static ability with the given ID.
    pub fn has_static_ability_id(&self, ability_id: StaticAbilityId) -> bool {
        self.abilities.iter().any(|a| {
            if let AbilityKind::Static(s) = &a.kind {
                s.id() == ability_id
            } else {
                false
            }
        })
    }

    /// Check if this object had a triggered ability with a trigger that matches the given display text.
    pub fn has_trigger_display(&self, display_text: &str) -> bool {
        self.abilities.iter().any(|a| {
            if let AbilityKind::Triggered(t) = &a.kind {
                t.trigger.display() == display_text
            } else {
                false
            }
        })
    }

    /// Check if this object had flying.
    pub fn has_flying(&self) -> bool {
        self.has_static_ability_id(StaticAbilityId::Flying)
    }

    /// Check if this object had deathtouch.
    pub fn has_deathtouch(&self) -> bool {
        self.has_static_ability_id(StaticAbilityId::Deathtouch)
    }

    /// Check if this object had lifelink.
    pub fn has_lifelink(&self) -> bool {
        self.has_static_ability_id(StaticAbilityId::Lifelink)
    }

    /// Check if this object had first strike.
    pub fn has_first_strike(&self) -> bool {
        self.has_static_ability_id(StaticAbilityId::FirstStrike)
    }

    /// Check if this object had double strike.
    pub fn has_double_strike(&self) -> bool {
        self.has_static_ability_id(StaticAbilityId::DoubleStrike)
    }

    /// Check if this object had trample.
    pub fn has_trample(&self) -> bool {
        self.has_static_ability_id(StaticAbilityId::Trample)
    }

    /// Check if this object had vigilance.
    pub fn has_vigilance(&self) -> bool {
        self.has_static_ability_id(StaticAbilityId::Vigilance)
    }

    /// Check if this object had haste.
    pub fn has_haste(&self) -> bool {
        self.has_static_ability_id(StaticAbilityId::Haste)
    }

    /// Check if this object had indestructible.
    pub fn has_indestructible(&self) -> bool {
        self.has_static_ability_id(StaticAbilityId::Indestructible)
    }

    /// Check if this object had hexproof.
    pub fn has_hexproof(&self) -> bool {
        self.has_static_ability_id(StaticAbilityId::Hexproof)
    }

    // === Counter checks ===

    /// Get the number of +1/+1 counters.
    pub fn plus_one_counters(&self) -> u32 {
        self.counters
            .get(&CounterType::PlusOnePlusOne)
            .copied()
            .unwrap_or(0)
    }

    /// Get the number of -1/-1 counters.
    pub fn minus_one_counters(&self) -> u32 {
        self.counters
            .get(&CounterType::MinusOneMinusOne)
            .copied()
            .unwrap_or(0)
    }

    /// Get the count of a specific counter type.
    pub fn counter_count(&self, counter_type: CounterType) -> u32 {
        self.counters.get(&counter_type).copied().unwrap_or(0)
    }

    // === Special checks ===

    /// Check if this creature had Undying and qualifies for return.
    /// Undying triggers when the creature dies without +1/+1 counters.
    pub fn qualifies_for_undying(&self) -> bool {
        self.is_creature() && self.has_trigger_display("Undying") && self.plus_one_counters() == 0
    }

    /// Check if this creature had Persist and qualifies for return.
    /// Persist triggers when the creature dies without -1/-1 counters.
    pub fn qualifies_for_persist(&self) -> bool {
        self.is_creature() && self.has_trigger_display("Persist") && self.minus_one_counters() == 0
    }

    /// Get the mana value (converted mana cost) of this object.
    pub fn mana_value(&self) -> u32 {
        if let Some(mana_value) = self.linked_face_mana_value {
            return mana_value;
        }
        self.mana_cost
            .as_ref()
            .map(|mc| {
                if self.zone == Zone::Stack {
                    mc.mana_value_with_x(self.x_value.unwrap_or(0))
                } else {
                    mc.mana_value()
                }
            })
            .unwrap_or(0)
    }

    /// Create a minimal snapshot for testing purposes.
    ///
    /// This creates a snapshot with sensible defaults that can be customized
    /// via the builder pattern methods.
    #[cfg(test)]
    pub fn for_testing(object_id: ObjectId, controller: PlayerId, name: &str) -> Self {
        Self::from(ObjectSnapshotFields {
            discard_characteristics_undefined: false,
            stack_kind: None,
            object_id,
            stable_id: object_id.into(),
            chosen_subtype: None,
            chosen_card_type: None,
            numeric_choice_memory: None,
            secret_chosen_subtype: None,
            chosen_object: None,
            kind: ObjectKind::Card,
            card: None,
            controller,
            owner: controller,
            name: name.to_string(),
            first_printed_set_name: None,
            mana_cost: None,
            colors: ColorSet::default(),
            supertypes: vec![],
            card_types: vec![],
            subtypes: vec![],
            compiled_card_text: String::new(),
            ability_labels: Vec::new(),
            other_face: None,
            other_face_name: None,
            linked_face_layout: LinkedFaceLayout::None,
            linked_face_mana_value: None,
            power: None,
            toughness: None,
            base_power: None,
            base_toughness: None,
            loyalty: None,
            defense: None,
            has_casting_ability: false,
            abilities: Arc::new(vec![]),
            queued_ability_slot: None,
            ability_origins: None,
            source_definition_metadata: None,
            aura_attach_filter: None,
            revealed_cast_definition: None,
            copiable_values: CopiableValues {
                name: name.to_string(),
                ..CopiableValues::default()
            },
            x_value: None,
            stack_cast: None,
            cast_order_this_turn: None,
            mana_spent_to_cast: ManaPool::default(),
            caster_mana_spent_to_cast: None,
            mana_spent_on_x: None,
            snow_mana_spent_to_cast: ManaPool::default(),
            mana_sources_spent_to_cast: Vec::new(),
            paid_optional_cost_objects: Default::default(),
            optional_costs_paid: crate::cost::OptionalCostsPaid::default(),
            named_payment_outcomes:Vec::new(),
            counters: std::collections::BTreeMap::new(),
            is_token: false,
            tapped: false,
            attacking: false,
            blocking: false,
            attacking_alone: false,
            blocking_alone: false,
            blocked_status: None,
            goaded: Some(false),
            suspected: Some(false),
            custom_statuses: Vec::new(),
            named_action_history: None,
            text_addition_sources: Vec::new(),
        entry_action_objects: Default::default(),
        cast_controlled_objects: None,
            ring_bearer: Some(false),
            flipped: false,
            face_down: false,
            transform_count: 0,
            attached_to: None,
            attachments: vec![],
            all_nonlegendary_creature_names: false,
            attachment_snapshots: Vec::new(),
            related_exiled_cards: Default::default(),
            was_enchanted: false,
            is_monstrous: false,
            class_level: 1,
            case_solved: false,
            is_prepared: false,
            is_commander: false,
            zone: Zone::Battlefield,
            noted_life_total: None,
            saddled: None,
        })
    }

    /// Set the card types for testing.
    #[cfg(test)]
    pub fn with_card_types(mut self, types: Vec<CardType>) -> Self {
        self.card_types = types.clone();
        self.copiable_values.card_types = types;
        self
    }

    /// Set power and toughness for testing.
    #[cfg(test)]
    pub fn with_pt(mut self, power: i32, toughness: i32) -> Self {
        self.power = Some(power);
        self.toughness = Some(toughness);
        self.base_power = Some(power);
        self.base_toughness = Some(toughness);
        self.copiable_values.power = Some(power);
        self.copiable_values.toughness = Some(toughness);
        self
    }

    /// Set subtypes for testing.
    #[cfg(test)]
    pub fn with_subtypes(mut self, subtypes: Vec<Subtype>) -> Self {
        self.subtypes = subtypes.clone();
        self.copiable_values.subtypes = subtypes;
        self
    }

    /// Set colors for testing.
    #[cfg(test)]
    pub fn with_colors(mut self, colors: ColorSet) -> Self {
        self.colors = colors;
        self.copiable_values.colors = colors;
        self
    }

    /// Set counters for testing.
    #[cfg(test)]
    pub fn with_counters(mut self, counters: std::collections::BTreeMap<CounterType, u32>) -> Self {
        self.counters = counters;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::game_state::GameState;
    use crate::mana::ManaSymbol;
    use crate::triggers::Trigger;

    fn grizzly_bears_object() -> Object {
        let card = CardBuilder::new(CardId::from_raw(1), "Grizzly Bears")
            .mana_cost(ManaCost::from_pips(vec![
                vec![ManaSymbol::Generic(1)],
                vec![ManaSymbol::Green],
            ]))
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Bear])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();

        Object::from_card(
            ObjectId::from_raw(1),
            &card,
            PlayerId::from_index(0),
            Zone::Battlefield,
        )
    }

    fn test_game_state() -> GameState {
        GameState::new(vec!["Alice".to_string()], 20)
    }

    #[test]
    fn snapshot_clones_detach_only_on_write() {
        let original = ObjectSnapshot::from_object(&grizzly_bears_object(), &test_game_state());
        let mut copy = original.clone();
        assert!(Arc::ptr_eq(&original.0, &copy.0));
        copy.name.clear();
        copy.power = Some(5);
        assert_eq!(original.name, "Grizzly Bears");
        assert_eq!(original.power, Some(2));
        assert_ne!(original, copy);
    }

    #[cfg(feature = "serialization")]
    #[test]
    fn shared_snapshot_keeps_public_wire_format() {
        let public = ObjectSnapshot::public_placeholder(
            ObjectId::from_raw(17), StableId::from(ObjectId::from_raw(17)),
            PlayerId::from_index(0), PlayerId::from_index(0), Zone::Hand,
        );
        let value = serde_json::to_value(&public).unwrap();
        assert_eq!(value, serde_json::to_value(&*public).unwrap());
        assert!(value.get("object_id").is_some());
        assert_eq!(serde_json::from_value::<ObjectSnapshot>(value).unwrap(), public);
    }

    #[test]
    fn test_snapshot_captures_basic_info() {
        let obj = grizzly_bears_object();
        let game = test_game_state();
        let snapshot = ObjectSnapshot::from_object(&obj, &game);

        assert_eq!(snapshot.name, "Grizzly Bears");
        assert_eq!(snapshot.object_id, obj.id);
        assert_eq!(snapshot.controller, PlayerId::from_index(0));
        assert_eq!(snapshot.power, Some(2));
        assert_eq!(snapshot.toughness, Some(2));
    }

    #[test]
    fn test_snapshot_type_checks() {
        let obj = grizzly_bears_object();
        let game = test_game_state();
        let snapshot = ObjectSnapshot::from_object(&obj, &game);

        assert!(snapshot.is_creature());
        assert!(!snapshot.is_land());
        assert!(!snapshot.is_artifact());
        assert!(snapshot.has_card_type(CardType::Creature));
        assert!(snapshot.has_subtype(&Subtype::Bear));
    }

    #[test]
    fn test_snapshot_captures_counters() {
        let mut obj = grizzly_bears_object();
        obj.add_counters(CounterType::PlusOnePlusOne, 3);
        obj.add_counters(CounterType::MinusOneMinusOne, 1);

        let game = test_game_state();
        let snapshot = ObjectSnapshot::from_object(&obj, &game);

        assert_eq!(snapshot.plus_one_counters(), 3);
        assert_eq!(snapshot.minus_one_counters(), 1);
        assert_eq!(snapshot.counter_count(CounterType::PlusOnePlusOne), 3);
        // Power should include counter modifications
        assert_eq!(snapshot.power, Some(4)); // 2 + 3 - 1
    }

    #[test]
    fn test_snapshot_captures_state() {
        let obj = grizzly_bears_object();
        let mut game = test_game_state();
        // Set state via GameState extension maps
        game.tap(obj.id);
        game.set_monstrous(obj.id);

        let snapshot = ObjectSnapshot::from_object(&obj, &game);

        assert!(snapshot.tapped);
        assert!(snapshot.is_monstrous);
    }

    #[test]
    fn test_undying_qualification() {
        use crate::ability::Ability;

        let mut obj = grizzly_bears_object();

        // Add undying trigger (now using Trigger struct)
        obj.abilities_mut()
            .push(Ability::triggered(Trigger::undying(), vec![]));

        let game = test_game_state();
        let snapshot = ObjectSnapshot::from_object(&obj, &game);
        assert!(snapshot.qualifies_for_undying());

        // Now add +1/+1 counter - should no longer qualify
        obj.add_counters(CounterType::PlusOnePlusOne, 1);
        let snapshot2 = ObjectSnapshot::from_object(&obj, &game);
        assert!(!snapshot2.qualifies_for_undying());
    }

    #[test]
    fn test_persist_qualification() {
        use crate::ability::Ability;

        let mut obj = grizzly_bears_object();

        // Add persist trigger (now using Trigger struct)
        obj.abilities_mut()
            .push(Ability::triggered(Trigger::persist(), vec![]));

        let game = test_game_state();
        let snapshot = ObjectSnapshot::from_object(&obj, &game);
        assert!(snapshot.qualifies_for_persist());

        // Now add -1/-1 counter - should no longer qualify
        obj.add_counters(CounterType::MinusOneMinusOne, 1);
        let snapshot2 = ObjectSnapshot::from_object(&obj, &game);
        assert!(!snapshot2.qualifies_for_persist());
    }

    #[test]
    fn test_mana_value() {
        let obj = grizzly_bears_object();
        let game = test_game_state();
        let snapshot = ObjectSnapshot::from_object(&obj, &game);

        // Grizzly Bears costs {1}{G} = mana value 2
        assert_eq!(snapshot.mana_value(), 2);
    }
}

#[cfg(test)]
mod checked_capture_tests;
