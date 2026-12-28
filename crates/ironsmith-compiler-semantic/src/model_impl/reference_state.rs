use crate::ChooseSpec;
use crate::color::ColorSet;
use crate::effect::EffectId;
use crate::filter::Comparison;
use crate::model::ast::EffectAst;
use crate::target::ObjectFilter;
use crate::types::{CardType, Subtype, Supertype};
use crate::zone::Zone;
use crate::{PlayerFilter, TagKey};
use std::sync::Arc;

use super::facts::LoweringFrame;

/// Compiler-only names for object antecedents that survive a change of subject.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotAntecedent {
    /// The object or objects named by the enclosing trigger.
    TriggerEvent,
    /// The spell or ability whose targets the trigger names.
    TriggeringStackTargets,
    /// The spell targeting this permanent, when the trigger names both.
    TargetingSpell,
    /// The previous object displaced by an explicit source subject.
    SourceSuperseded,
    /// The affected object bound as `it` by an event replacement.
    RuntimeBoundIt,
    /// The most recent exiled collection exported by lowering.
    LastExiledCollection,
}

#[derive(Debug, Clone, PartialEq)]
enum SnapshotBinding {
    Alias((TagKey, TagKey)),
    Antecedent(SnapshotAntecedent, TagKey),
}

/// One ordered record of the object bindings visible in a reference scope.
/// Named aliases may have multiple values. Antecedents have one value per
/// role. Cost lookup searches both in reverse binding order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SnapshotBindings(Vec<SnapshotBinding>);

impl SnapshotBindings {
    pub fn aliases(&self) -> impl DoubleEndedIterator<Item = &(TagKey, TagKey)> {
        self.0.iter().filter_map(|binding| match binding {
            SnapshotBinding::Alias(pair) => Some(pair),
            SnapshotBinding::Antecedent(..) => None,
        })
    }

    pub fn objects(&self) -> impl DoubleEndedIterator<Item = &TagKey> {
        self.0.iter().map(|binding| match binding {
            SnapshotBinding::Alias((_, tag)) | SnapshotBinding::Antecedent(_, tag) => tag,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn add_alias(&mut self, pair: (TagKey, TagKey)) {
        self.0.push(SnapshotBinding::Alias(pair));
    }

    pub fn remove_alias(&mut self, alias: &TagKey) {
        self.0
            .retain(|binding| !matches!(binding, SnapshotBinding::Alias((key, _)) if key == alias));
    }

    pub fn replace_alias(&mut self, pair: (TagKey, TagKey)) {
        self.remove_alias(&pair.0);
        self.add_alias(pair);
    }

    pub fn lookup(&self, alias: impl AsRef<str>) -> Option<&TagKey> {
        self.aliases()
            .find(|(existing, _)| existing.as_str() == alias.as_ref())
            .map(|(_, tag)| tag)
    }

    pub fn antecedent(&self, role: SnapshotAntecedent) -> Option<&TagKey> {
        self.0.iter().find_map(|binding| match binding {
            SnapshotBinding::Antecedent(bound, tag) if *bound == role => Some(tag),
            _ => None,
        })
    }

    pub fn set_antecedent(&mut self, role: SnapshotAntecedent, tag: Option<TagKey>) {
        self.0.retain(
            |binding| !matches!(binding, SnapshotBinding::Antecedent(bound, _) if *bound == role),
        );
        if let Some(tag) = tag {
            self.0.push(SnapshotBinding::Antecedent(role, tag));
        }
    }
}

impl Extend<(TagKey, TagKey)> for SnapshotBindings {
    fn extend<T: IntoIterator<Item = (TagKey, TagKey)>>(&mut self, pairs: T) {
        self.0.extend(pairs.into_iter().map(SnapshotBinding::Alias));
    }
}

impl From<Vec<(TagKey, TagKey)>> for SnapshotBindings {
    fn from(pairs: Vec<(TagKey, TagKey)>) -> Self {
        Self(pairs.into_iter().map(SnapshotBinding::Alias).collect())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum RefState<T> {
    Known(T),
    Unknown,
    Ambiguous,
}

/// A stable object target introduced by an earlier declaration in the same
/// resolving instruction. Reference resolution retains every independently
/// declared slot so a later definite description can select the unique slot
/// whose typed filter it refines.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectTargetBinding {
    pub tag: TagKey,
    pub discriminator: ObjectTargetDiscriminator,
}

/// Typed characteristics that distinguish independently declared object
/// target slots. Presentation-only filter fields are intentionally absent.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectTargetDiscriminator {
    zone: Option<Zone>,
    controller: Option<PlayerFilter>,
    owner: Option<PlayerFilter>,
    card_types: Vec<CardType>,
    all_card_types: Vec<CardType>,
    excluded_card_types: Vec<CardType>,
    subtypes: Vec<Subtype>,
    all_subtypes: Vec<Subtype>,
    excluded_subtypes: Vec<Subtype>,
    supertypes: Vec<Supertype>,
    excluded_supertypes: Vec<Supertype>,
    colors: Option<ColorSet>,
    required_colors: Option<ColorSet>,
    colorless: bool,
    multicolored: bool,
    monocolored: bool,
    token: bool,
    nontoken: bool,
    tapped: bool,
    untapped: bool,
    attacking: bool,
    blocking: bool,
    power: Option<Comparison>,
    toughness: Option<Comparison>,
    mana_value: Option<Comparison>,
    name: Option<String>,
}

impl ObjectTargetDiscriminator {
    pub fn from_filter(filter: &ObjectFilter) -> Self {
        Self {
            zone: filter.zone,
            controller: filter.controller.clone(),
            owner: filter.owner.clone(),
            card_types: filter.card_types.clone(),
            all_card_types: filter.all_card_types.clone(),
            excluded_card_types: filter.excluded_card_types.clone(),
            subtypes: filter.subtypes.clone(),
            all_subtypes: filter.all_subtypes.clone(),
            excluded_subtypes: filter.excluded_subtypes.clone(),
            supertypes: filter.supertypes.clone(),
            excluded_supertypes: filter.excluded_supertypes.clone(),
            colors: filter.colors,
            required_colors: filter.required_colors,
            colorless: filter.colorless,
            multicolored: filter.multicolored,
            monocolored: filter.monocolored,
            token: filter.token,
            nontoken: filter.nontoken,
            tapped: filter.tapped,
            untapped: filter.untapped,
            attacking: filter.attacking,
            blocking: filter.blocking,
            power: filter.power.clone(),
            toughness: filter.toughness.clone(),
            mana_value: filter.mana_value.clone(),
            name: filter.name.clone(),
        }
    }

    pub fn matches_filter(&self, filter: &ObjectFilter) -> bool {
        self == &Self::from_filter(filter)
    }

    /// Whether this slot names an object on the stack (a spell or ability).
    pub fn names_stack_object(&self) -> bool {
        self.zone == Some(Zone::Stack)
    }

    /// The zone this slot is known to occupy, if any.
    pub fn zone(&self) -> Option<Zone> {
        self.zone
    }

    /// Card types this slot is known to have, including those implied by its
    /// subtypes ("a Forest" is a land, "an Equipment" an artifact).
    pub fn implied_card_types(&self) -> Vec<CardType> {
        implied_card_types(
            self.card_types.iter().chain(&self.all_card_types),
            self.subtypes.iter().chain(&self.all_subtypes),
        )
    }
}

/// Card types stated by a filter's head noun, including those implied by its
/// subtypes.
pub fn filter_implied_card_types(filter: &ObjectFilter) -> Vec<CardType> {
    implied_card_types(
        filter.card_types.iter().chain(&filter.all_card_types),
        filter.subtypes.iter().chain(&filter.all_subtypes),
    )
}

fn implied_card_types<'a>(
    card_types: impl Iterator<Item = &'a CardType>,
    subtypes: impl Iterator<Item = &'a Subtype>,
) -> Vec<CardType> {
    let mut implied = Vec::new();
    let mut push = |card_type: CardType| {
        if !implied.contains(&card_type) {
            implied.push(card_type);
        }
    };
    for card_type in card_types {
        push(*card_type);
    }
    for subtype in subtypes {
        if subtype.is_creature_type() {
            push(CardType::Creature);
        } else if subtype.is_land_subtype() {
            push(CardType::Land);
        } else if subtype.is_artifact_subtype() {
            push(CardType::Artifact);
        } else if subtype.is_enchantment_subtype() {
            push(CardType::Enchantment);
        } else if subtype.is_planeswalker_subtype() {
            push(CardType::Planeswalker);
        }
    }
    implied
}

impl ObjectTargetDiscriminator {
    /// Whether a definite description ("that creature") can name this slot:
    /// every characteristic the description states agrees with the slot,
    /// while characteristics it leaves unstated ("that creature" after
    /// "target creature you don't control") do not disqualify it.
    pub fn is_described_by(&self, filter: &ObjectFilter) -> bool {
        let reference = Self::from_filter(filter);
        let unstated = Self::from_filter(&ObjectFilter::default());
        macro_rules! agrees {
            ($($field:ident),* $(,)?) => {
                true $(&& (reference.$field == unstated.$field || reference.$field == self.$field))*
            };
        }
        agrees!(
            zone,
            controller,
            owner,
            card_types,
            all_card_types,
            excluded_card_types,
            subtypes,
            all_subtypes,
            excluded_subtypes,
            supertypes,
            excluded_supertypes,
            colors,
            required_colors,
            colorless,
            multicolored,
            monocolored,
            token,
            nontoken,
            tapped,
            untapped,
            attacking,
            blocking,
            power,
            toughness,
            mana_value,
            name,
        )
    }
}

impl ObjectTargetBinding {
    pub fn new(tag: TagKey, filter: &ObjectFilter) -> Self {
        Self {
            tag,
            discriminator: ObjectTargetDiscriminator::from_filter(filter),
        }
    }
}

pub fn join_object_target_bindings(
    left: &Arc<Vec<ObjectTargetBinding>>,
    right: &Arc<Vec<ObjectTargetBinding>>,
) -> Arc<Vec<ObjectTargetBinding>> {
    Arc::new(
        left.iter()
            .filter(|binding| right.contains(binding))
            .cloned()
            .collect(),
    )
}

/// One exact activation counter-removal producer, separate from announced X.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CounterRemovalCostReference {
    pub effect_id: EffectId,
    pub counter_type: Option<ironsmith_core::CounterType>,
    pub can_announce_quantity: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ReferenceFrame {
    pub last_effect_id: Option<EffectId>,
    pub last_library_search_effect_id: Option<EffectId>,
    pub counter_removal_cost: Option<CounterRemovalCostReference>,
    pub last_object_tag: Option<TagKey>,
    pub last_card_name_choice_tag: Option<TagKey>,
    pub last_value_comparison: Option<(crate::effect::Value, crate::effect::Value)>,
    pub recent_object_target_bindings: Arc<Vec<ObjectTargetBinding>>,
    pub snapshot_bindings: SnapshotBindings,
    pub last_it_choice_is_set: bool,
    pub last_player_filter: Option<PlayerFilter>,
    pub source_object_antecedent: bool,
    pub recent_player_choice_tags: Vec<TagKey>,
    pub iterated_player: bool,
    pub iterated_object: bool,
    pub auto_tag_object_targets: bool,
    pub force_auto_tag_object_targets: bool,
    pub allow_life_event_value: bool,
    pub allow_excess_damage_event_value: bool,
    pub milling_event_filter: Option<std::sync::Arc<ObjectFilter>>,
    pub dice_event_grouped: Option<bool>,
    pub cast_event_quantity: Option<ironsmith_core::CastEventQuantity>,
    pub life_event_binding: Option<std::sync::Arc<crate::trigger_references::LifeEventBinding>>,
    pub life_amount_producers: std::sync::Arc<Vec<crate::trigger_references::LifeAmountProducer>>,
    pub die_result_producers: std::sync::Arc<Vec<Option<EffectId>>>,
    pub coin_result_producers: std::sync::Arc<Vec<Option<EffectId>>>,
    pub number_result_producers: std::sync::Arc<Vec<Option<EffectId>>>,
    pub color_result_producers: std::sync::Arc<Vec<Option<EffectId>>>,
    pub reveal_result_producers: std::sync::Arc<Vec<Option<EffectId>>>,
    pub bind_unbound_x_to_last_effect: bool,
    pub has_announced_x: bool,
}

impl ReferenceFrame {
    pub fn from_lowering_frame(frame: &LoweringFrame) -> Self {
        Self {
            last_effect_id: frame.last_effect_id,
            last_library_search_effect_id: frame.last_library_search_effect_id,
            counter_removal_cost: frame.counter_removal_cost,
            last_object_tag: frame.last_object_tag.clone(),
            last_card_name_choice_tag: frame.last_card_name_choice_tag.clone(),
            last_value_comparison: frame.last_value_comparison.clone(),
            recent_object_target_bindings: Arc::default(),
            snapshot_bindings: {
                // "Those cards" can still name the exiled collection after a
                // token creation becomes the most recent object.
                let mut bindings = frame.snapshot_bindings.clone();
                bindings.set_antecedent(
                    SnapshotAntecedent::LastExiledCollection,
                    frame.last_exiled_collection_tag.clone(),
                );
                bindings
            },
            last_it_choice_is_set: frame.last_it_choice_is_set,
            last_player_filter: frame.last_player_filter.clone(),
            source_object_antecedent: frame.source_object_antecedent,
            recent_player_choice_tags: frame.recent_player_choice_tags.clone(),
            iterated_player: frame.iterated_player,
            iterated_object: frame.iterated_object,
            auto_tag_object_targets: frame.auto_tag_object_targets,
            force_auto_tag_object_targets: frame.force_auto_tag_object_targets,
            allow_life_event_value: frame.allow_life_event_value,
            allow_excess_damage_event_value: frame.allow_excess_damage_event_value,
            milling_event_filter: frame.milling_event_filter.clone(),
            dice_event_grouped: frame.dice_event_grouped,
            cast_event_quantity: frame.cast_event_quantity,
            life_event_binding: frame.life_event_binding.clone(),
            life_amount_producers: frame.life_amount_producers.clone(),
            die_result_producers: frame.die_result_producers.clone(),
            coin_result_producers: frame.coin_result_producers.clone(),
            number_result_producers: frame.number_result_producers.clone(),
            color_result_producers: frame.color_result_producers.clone(),
            reveal_result_producers: frame.reveal_result_producers.clone(),
            bind_unbound_x_to_last_effect: frame.bind_unbound_x_to_last_effect,
            has_announced_x: frame.has_announced_x,
        }
    }

    pub fn to_lowering_frame(&self) -> LoweringFrame {
        LoweringFrame {
            declared_target_references: Vec::new(),
            last_effect_id: self.last_effect_id,
            last_library_search_effect_id: self.last_library_search_effect_id,
            counter_removal_cost: self.counter_removal_cost,
            last_object_tag: self.last_object_tag.clone(),
            last_card_name_choice_tag: self.last_card_name_choice_tag.clone(),
            last_value_comparison: self.last_value_comparison.clone(),
            snapshot_bindings: self.snapshot_bindings.clone(),
            token_copy_sources: Vec::new(),
            created_token_names: Vec::new(),
            last_it_choice_is_set: self.last_it_choice_is_set,
            last_revealed_tag: None,
            last_revealed_zone: None,
            last_revealed_player_filter: None,
            last_exiled_collection_tag: None,
            last_exiled_collection_is_plural: false,
            last_player_filter: self.last_player_filter.clone(),
            source_object_antecedent: self.source_object_antecedent,
            recent_player_choice_tags: self.recent_player_choice_tags.clone(),
            iterated_player: self.iterated_player,
            iterated_object: self.iterated_object,
            auto_tag_object_targets: self.auto_tag_object_targets,
            force_auto_tag_object_targets: self.force_auto_tag_object_targets,
            allow_life_event_value: self.allow_life_event_value,
            allow_excess_damage_event_value: self.allow_excess_damage_event_value,
            milling_event_filter: self.milling_event_filter.clone(),
            dice_event_grouped: self.dice_event_grouped,
            cast_event_quantity: self.cast_event_quantity,
            life_event_binding: self.life_event_binding.clone(),
            life_amount_producers: self.life_amount_producers.clone(),
            die_result_producers: self.die_result_producers.clone(),
            coin_result_producers: self.coin_result_producers.clone(),
            number_result_producers: self.number_result_producers.clone(),
            color_result_producers: self.color_result_producers.clone(),
            reveal_result_producers: self.reveal_result_producers.clone(),
            bind_unbound_x_to_last_effect: self.bind_unbound_x_to_last_effect,
            has_announced_x: self.has_announced_x,
        }
    }
}

impl<T: Clone + PartialEq> RefState<T> {
    pub fn from_option(value: Option<T>) -> Self {
        match value {
            Some(value) => Self::Known(value),
            None => Self::Unknown,
        }
    }

    pub fn into_option(self) -> Option<T> {
        match self {
            Self::Known(value) => Some(value),
            Self::Unknown | Self::Ambiguous => None,
        }
    }

    pub fn join(left: &Self, right: &Self) -> Self {
        match (left, right) {
            (Self::Known(left), Self::Known(right)) if left == right => Self::Known(left.clone()),
            (Self::Unknown, Self::Unknown) => Self::Unknown,
            (Self::Ambiguous, _) | (_, Self::Ambiguous) => Self::Ambiguous,
            (Self::Known(_), Self::Known(_)) => Self::Ambiguous,
            (Self::Known(_), Self::Unknown) | (Self::Unknown, Self::Known(_)) => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReferenceImports {
    /// X already belongs to this spell or activation's announced payment.
    /// Result branches must not reinterpret it as their local outcome.
    pub has_announced_x: bool,
    pub last_object_tag: Option<TagKey>,
    pub last_card_name_choice_tag: Option<TagKey>,
    pub last_value_comparison: Option<(crate::effect::Value, crate::effect::Value)>,
    pub recent_object_target_bindings: Arc<Vec<ObjectTargetBinding>>,
    /// Bindings inherited alongside `last_object_tag` when lowering a nested scope.
    pub snapshot_bindings: SnapshotBindings,
    pub last_it_choice_is_set: bool,
    pub iterated_object: bool,
    pub last_player_filter: Option<PlayerFilter>,
    pub source_object_antecedent: bool,
    pub last_effect_id: Option<EffectId>,
    pub last_library_search_effect_id: Option<EffectId>,
    pub counter_removal_cost: Option<CounterRemovalCostReference>,
}

impl ReferenceImports {
    pub fn is_empty(&self) -> bool {
        !self.has_announced_x
            && self.last_value_comparison.is_none()
            && self.last_object_tag.is_none()
            && self.last_card_name_choice_tag.is_none()
            && self.recent_object_target_bindings.is_empty()
            && self.snapshot_bindings.is_empty()
            && !self.last_it_choice_is_set
            && !self.iterated_object
            && self.last_player_filter.is_none()
            && !self.source_object_antecedent
            && self.last_effect_id.is_none()
            && self.last_library_search_effect_id.is_none()
            && self.counter_removal_cost.is_none()
    }

    pub fn with_last_object_tag(tag: impl Into<TagKey>) -> Self {
        Self {
            last_object_tag: Some(tag.into()),
            last_card_name_choice_tag: None,
            last_it_choice_is_set: false,
            iterated_object: false,
            ..Default::default()
        }
    }

    pub fn from_frame(frame: &ReferenceFrame) -> Self {
        Self {
            has_announced_x: frame.has_announced_x,
            last_object_tag: frame.last_object_tag.clone(),
            last_card_name_choice_tag: frame.last_card_name_choice_tag.clone(),
            last_value_comparison: frame.last_value_comparison.clone(),
            recent_object_target_bindings: frame.recent_object_target_bindings.clone(),
            snapshot_bindings: frame.snapshot_bindings.clone(),
            last_it_choice_is_set: frame.last_it_choice_is_set,
            iterated_object: frame.iterated_object,
            last_player_filter: frame.last_player_filter.clone(),
            source_object_antecedent: frame.source_object_antecedent,
            last_effect_id: frame.last_effect_id,
            last_library_search_effect_id: frame.last_library_search_effect_id,
            counter_removal_cost: frame.counter_removal_cost,
        }
    }

    pub fn from_lowering_frame(frame: &LoweringFrame) -> Self {
        Self::from_frame(&ReferenceFrame::from_lowering_frame(frame))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReferenceEnv {
    pub last_object_tag: RefState<TagKey>,
    pub last_card_name_choice_tag: RefState<TagKey>,
    pub last_value_comparison: RefState<(crate::effect::Value, crate::effect::Value)>,
    pub recent_object_target_bindings: Arc<Vec<ObjectTargetBinding>>,
    /// Parse-time tag aliases bound by `SnapshotLastObjectTag`, mapping a stable
    /// parse-time placeholder tag to the concrete tag captured from
    /// `last_object_tag` at snapshot time. Survives later `last_object_tag`
    /// clobbers so composed effects can still reference an earlier looked pool.
    pub snapshot_bindings: SnapshotBindings,
    pub last_it_choice_is_set: bool,
    pub last_player_filter: RefState<PlayerFilter>,
    pub source_object_antecedent: bool,
    pub last_effect_id: RefState<EffectId>,
    pub last_library_search_effect_id: RefState<EffectId>,
    pub counter_removal_cost: Option<CounterRemovalCostReference>,
    pub iterated_player: bool,
    pub iterated_object: bool,
    pub allow_life_event_value: bool,
    pub allow_excess_damage_event_value: bool,
    pub milling_event_filter: Option<std::sync::Arc<ObjectFilter>>,
    pub dice_event_grouped: Option<bool>,
    pub cast_event_quantity: Option<ironsmith_core::CastEventQuantity>,
    pub life_event_binding: Option<std::sync::Arc<crate::trigger_references::LifeEventBinding>>,
    pub life_amount_producers: std::sync::Arc<Vec<crate::trigger_references::LifeAmountProducer>>,
    pub die_result_producers: std::sync::Arc<Vec<Option<EffectId>>>,
    pub coin_result_producers: std::sync::Arc<Vec<Option<EffectId>>>,
    pub number_result_producers: std::sync::Arc<Vec<Option<EffectId>>>,
    pub color_result_producers: std::sync::Arc<Vec<Option<EffectId>>>,
    pub reveal_result_producers: std::sync::Arc<Vec<Option<EffectId>>>,
    pub bind_unbound_x_to_last_effect: bool,
    pub has_announced_x: bool,
}

impl Default for ReferenceEnv {
    fn default() -> Self {
        Self {
            last_object_tag: RefState::Unknown,
            last_card_name_choice_tag: RefState::Unknown,
            last_value_comparison: RefState::Unknown,
            recent_object_target_bindings: Arc::default(),
            snapshot_bindings: SnapshotBindings::default(),
            last_it_choice_is_set: false,
            last_player_filter: RefState::Unknown,
            source_object_antecedent: false,
            last_effect_id: RefState::Unknown,
            last_library_search_effect_id: RefState::Unknown,
            counter_removal_cost: None,
            iterated_player: false,
            iterated_object: false,
            allow_life_event_value: false,
            allow_excess_damage_event_value: false,
            milling_event_filter: None,
            dice_event_grouped: None,
            cast_event_quantity: None,
            life_event_binding: None,
            life_amount_producers: Default::default(),
            die_result_producers: Default::default(),
            coin_result_producers: Default::default(),
            number_result_producers: Default::default(),
            color_result_producers: Default::default(),
            reveal_result_producers: Default::default(),
            bind_unbound_x_to_last_effect: false,
            has_announced_x: false,
        }
    }
}

impl ReferenceEnv {
    pub fn from_imports(
        imports: &ReferenceImports,
        iterated_player: bool,
        allow_life_event_value: bool,
        bind_unbound_x_to_last_effect: bool,
        initial_last_effect_id: Option<EffectId>,
    ) -> Self {
        Self {
            last_object_tag: RefState::from_option(imports.last_object_tag.clone()),
            last_card_name_choice_tag: RefState::from_option(imports.last_card_name_choice_tag.clone()),
            last_value_comparison: RefState::from_option(imports.last_value_comparison.clone()),
            recent_object_target_bindings: imports.recent_object_target_bindings.clone(),
            snapshot_bindings: imports.snapshot_bindings.clone(),
            last_it_choice_is_set: imports.last_it_choice_is_set,
            last_player_filter: RefState::from_option(imports.last_player_filter.clone()),
            source_object_antecedent: imports.source_object_antecedent,
            last_effect_id: RefState::from_option(
                imports.last_effect_id.or(initial_last_effect_id),
            ),
            last_library_search_effect_id: RefState::from_option(
                imports.last_library_search_effect_id,
            ),
            counter_removal_cost: imports.counter_removal_cost,
            iterated_player,
            iterated_object: imports.iterated_object,
            allow_life_event_value,
            allow_excess_damage_event_value: false,
            milling_event_filter: None,
            dice_event_grouped: None,
            cast_event_quantity: None,
            life_event_binding: None,
            life_amount_producers: Default::default(),
            die_result_producers: Default::default(),
            coin_result_producers: Default::default(),
            number_result_producers: Default::default(),
            color_result_producers: Default::default(),
            reveal_result_producers: Default::default(),
            bind_unbound_x_to_last_effect,
            has_announced_x: imports.has_announced_x,
        }
    }

    pub fn from_frame(frame: &ReferenceFrame) -> Self {
        Self {
            last_object_tag: RefState::from_option(frame.last_object_tag.clone()),
            last_card_name_choice_tag: RefState::from_option(frame.last_card_name_choice_tag.clone()),
            last_value_comparison: RefState::from_option(frame.last_value_comparison.clone()),
            recent_object_target_bindings: frame.recent_object_target_bindings.clone(),
            snapshot_bindings: frame.snapshot_bindings.clone(),
            last_it_choice_is_set: frame.last_it_choice_is_set,
            last_player_filter: RefState::from_option(frame.last_player_filter.clone()),
            source_object_antecedent: frame.source_object_antecedent,
            last_effect_id: RefState::from_option(frame.last_effect_id),
            last_library_search_effect_id: RefState::from_option(
                frame.last_library_search_effect_id,
            ),
            counter_removal_cost: frame.counter_removal_cost,
            iterated_player: frame.iterated_player,
            iterated_object: frame.iterated_object,
            allow_life_event_value: frame.allow_life_event_value,
            allow_excess_damage_event_value: frame.allow_excess_damage_event_value,
            milling_event_filter: frame.milling_event_filter.clone(),
            dice_event_grouped: frame.dice_event_grouped,
            cast_event_quantity: frame.cast_event_quantity,
            life_event_binding: frame.life_event_binding.clone(),
            life_amount_producers: frame.life_amount_producers.clone(),
            die_result_producers: frame.die_result_producers.clone(),
            coin_result_producers: frame.coin_result_producers.clone(),
            number_result_producers: frame.number_result_producers.clone(),
            color_result_producers: frame.color_result_producers.clone(),
            reveal_result_producers: frame.reveal_result_producers.clone(),
            bind_unbound_x_to_last_effect: frame.bind_unbound_x_to_last_effect,
            has_announced_x: frame.has_announced_x,
        }
    }

    pub fn from_lowering_frame(frame: &LoweringFrame) -> Self {
        Self::from_frame(&ReferenceFrame::from_lowering_frame(frame))
    }

    pub fn to_frame(
        &self,
        auto_tag_object_targets: bool,
        force_auto_tag_object_targets: bool,
    ) -> ReferenceFrame {
        ReferenceFrame {
            last_effect_id: self.last_effect_id.clone().into_option(),
            last_library_search_effect_id: self.last_library_search_effect_id.clone().into_option(),
            counter_removal_cost: self.counter_removal_cost,
            last_object_tag: self.last_object_tag.clone().into_option(),
            last_card_name_choice_tag: self.last_card_name_choice_tag.clone().into_option(),
            last_value_comparison: self.last_value_comparison.clone().into_option(),
            recent_object_target_bindings: self.recent_object_target_bindings.clone(),
            snapshot_bindings: self.snapshot_bindings.clone(),
            last_it_choice_is_set: self.last_it_choice_is_set,
            last_player_filter: self.last_player_filter.clone().into_option(),
            source_object_antecedent: self.source_object_antecedent,
            recent_player_choice_tags: Vec::new(),
            iterated_player: self.iterated_player,
            iterated_object: self.iterated_object,
            auto_tag_object_targets: auto_tag_object_targets || force_auto_tag_object_targets,
            force_auto_tag_object_targets,
            allow_life_event_value: self.allow_life_event_value,
            allow_excess_damage_event_value: self.allow_excess_damage_event_value,
            milling_event_filter: self.milling_event_filter.clone(),
            dice_event_grouped: self.dice_event_grouped,
            cast_event_quantity: self.cast_event_quantity,
            life_event_binding: self.life_event_binding.clone(),
            life_amount_producers: self.life_amount_producers.clone(),
            die_result_producers: self.die_result_producers.clone(),
            coin_result_producers: self.coin_result_producers.clone(),
            number_result_producers: self.number_result_producers.clone(),
            color_result_producers: self.color_result_producers.clone(),
            reveal_result_producers: self.reveal_result_producers.clone(),
            bind_unbound_x_to_last_effect: self.bind_unbound_x_to_last_effect,
            has_announced_x: self.has_announced_x,
        }
    }

    pub fn to_lowering_frame(
        &self,
        auto_tag_object_targets: bool,
        force_auto_tag_object_targets: bool,
    ) -> LoweringFrame {
        self.to_frame(auto_tag_object_targets, force_auto_tag_object_targets)
            .to_lowering_frame()
    }

    pub fn known_last_object_tag(&self) -> Option<&TagKey> {
        match &self.last_object_tag {
            RefState::Known(tag) => Some(tag),
            RefState::Unknown | RefState::Ambiguous => None,
        }
    }

    pub fn known_last_player_filter(&self) -> Option<&PlayerFilter> {
        match &self.last_player_filter {
            RefState::Known(filter) => Some(filter),
            RefState::Unknown | RefState::Ambiguous => None,
        }
    }

    pub fn has_source_object_antecedent(&self) -> bool {
        self.source_object_antecedent
    }

    pub fn known_last_effect_id(&self) -> Option<EffectId> {
        match self.last_effect_id {
            RefState::Known(id) => Some(id),
            RefState::Unknown | RefState::Ambiguous => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReferenceExports {
    pub has_announced_x: bool,
    pub last_object_tag: RefState<TagKey>,
    pub last_card_name_choice_tag: RefState<TagKey>,
    pub last_value_comparison: RefState<(crate::effect::Value, crate::effect::Value)>,
    pub recent_object_target_bindings: Arc<Vec<ObjectTargetBinding>>,
    pub last_it_choice_is_set: bool,
    pub last_player_filter: RefState<PlayerFilter>,
    pub source_object_antecedent: bool,
    pub last_effect_id: RefState<EffectId>,
    pub last_library_search_effect_id: RefState<EffectId>,
    pub counter_removal_cost: Option<CounterRemovalCostReference>,
    pub iterated_player: bool,
}

impl Default for ReferenceExports {
    fn default() -> Self {
        Self {
            has_announced_x: false,
            last_object_tag: RefState::Unknown,
            last_card_name_choice_tag: RefState::Unknown,
            last_value_comparison: RefState::Unknown,
            recent_object_target_bindings: Arc::default(),
            last_it_choice_is_set: false,
            last_player_filter: RefState::Unknown,
            source_object_antecedent: false,
            last_effect_id: RefState::Unknown,
            last_library_search_effect_id: RefState::Unknown,
            counter_removal_cost: None,
            iterated_player: false,
        }
    }
}

impl ReferenceExports {
    pub fn from_env(env: &ReferenceEnv) -> Self {
        Self {
            has_announced_x: env.has_announced_x,
            last_object_tag: env.last_object_tag.clone(),
            last_card_name_choice_tag: env.last_card_name_choice_tag.clone(),
            last_value_comparison: env.last_value_comparison.clone(),
            recent_object_target_bindings: env.recent_object_target_bindings.clone(),
            last_it_choice_is_set: env.last_it_choice_is_set,
            last_player_filter: env.last_player_filter.clone(),
            source_object_antecedent: env.source_object_antecedent,
            last_effect_id: env.last_effect_id.clone(),
            last_library_search_effect_id: env.last_library_search_effect_id.clone(),
            counter_removal_cost: env.counter_removal_cost,
            iterated_player: env.iterated_player,
        }
    }

    pub fn join(left: &Self, right: &Self) -> Self {
        Self {
            has_announced_x: left.has_announced_x && right.has_announced_x,
            last_object_tag: RefState::join(&left.last_object_tag, &right.last_object_tag),
            last_card_name_choice_tag: RefState::join(&left.last_card_name_choice_tag, &right.last_card_name_choice_tag),
            last_value_comparison: RefState::join(
                &left.last_value_comparison,
                &right.last_value_comparison,
            ),
            recent_object_target_bindings: join_object_target_bindings(
                &left.recent_object_target_bindings,
                &right.recent_object_target_bindings,
            ),
            last_it_choice_is_set: left.last_it_choice_is_set && right.last_it_choice_is_set,
            last_player_filter: RefState::join(&left.last_player_filter, &right.last_player_filter),
            source_object_antecedent: left.source_object_antecedent
                && right.source_object_antecedent,
            last_effect_id: RefState::join(&left.last_effect_id, &right.last_effect_id),
            last_library_search_effect_id: RefState::join(
                &left.last_library_search_effect_id,
                &right.last_library_search_effect_id,
            ),
            counter_removal_cost: if left.counter_removal_cost == right.counter_removal_cost { left.counter_removal_cost } else { None },
            iterated_player: left.iterated_player && right.iterated_player,
        }
    }

    pub fn to_imports(&self) -> ReferenceImports {
        ReferenceImports {
            has_announced_x: self.has_announced_x,
            last_object_tag: self.last_object_tag.clone().into_option(),
            last_card_name_choice_tag: self.last_card_name_choice_tag.clone().into_option(),
            last_value_comparison: self.last_value_comparison.clone().into_option(),
            recent_object_target_bindings: self.recent_object_target_bindings.clone(),
            snapshot_bindings: SnapshotBindings::default(),
            last_it_choice_is_set: self.last_it_choice_is_set,
            iterated_object: false,
            last_player_filter: self.last_player_filter.clone().into_option(),
            source_object_antecedent: self.source_object_antecedent,
            last_effect_id: self.last_effect_id.clone().into_option(),
            last_library_search_effect_id: self.last_library_search_effect_id.clone().into_option(),
            counter_removal_cost: self.counter_removal_cost,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LoweredEffects {
    pub effects: crate::resolution::ResolutionProgram,
    pub choices: Vec<ChooseSpec>,
    pub exports: ReferenceExports,
}

#[derive(Debug, Clone)]
pub struct AnnotatedEffect {
    pub effect: EffectAst,
    pub in_env: ReferenceEnv,
    pub out_env: ReferenceEnv,
    pub assigned_effect_id: Option<EffectId>,
    pub auto_tag_object_targets: bool,
    /// The tag ordinal annotation had reached before this effect. Ordinals
    /// below it are spent (persisted discard/return results, earlier
    /// predictions); lowering starts the effect from here so a nested
    /// re-annotation of its body ("you may exile ...", "for each of them,
    /// create ...") predicts the same result names the outer annotation
    /// already handed to later references.
    pub tag_id_floor: u32,
}

#[derive(Debug, Clone)]
pub struct AnnotatedEffectSequence {
    pub effects: Vec<AnnotatedEffect>,
    pub final_env: ReferenceEnv,
}
