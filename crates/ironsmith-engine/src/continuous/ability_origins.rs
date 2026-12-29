//! Runtime identity of abilities, independent of their semantic definitions.
use super::ContinuousEffect;
use crate::ability::Ability;
use crate::ids::{CardId, ObjectId};
use crate::object::SharedVec;
use crate::static_abilities::StaticAbilityInstanceId;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// Stable occurrence of the ability generating one branch of a static effect.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ContinuousAbilityOrigin {
    pub host: ObjectId,
    pub ability: AbilityOrigin,
    pub printed_face: Option<CardId>,
    pub branch: usize,
}

#[derive(Debug, Clone)]
pub struct AbilityEffectOrigin {
    source: ObjectId,
    replaces_rules_text: bool,
    registration_id: Option<super::ContinuousEffectId>,
    linked_exile_group: Option<super::ContinuousEffectGroupId>,
    linked_exile_self_grant_owner: Option<Box<crate::linked_exile::LinkedExileOwner>>,
    timestamp: u64,
    static_ability: Option<StaticAbilityInstanceId>,
    generated_by: Option<Box<ContinuousAbilityOrigin>>,
    // Captured only for the proved source-only Class gate. This never changes
    // ordinary Effect identity or another consumer's acquisition namespace.
    linked_exile_root_pair: Option<(ironsmith_core::LinkedExilePair, u32)>,
}
impl PartialEq for AbilityEffectOrigin {
    fn eq(&self, other: &Self) -> bool {
        match (self.registration_id, other.registration_id) {
            (Some(a), Some(b)) => a == b,
            (Some(_), None) | (None, Some(_)) => false,
            (None, None) => match (&self.generated_by, &other.generated_by) {
                (Some(a), Some(b)) => a == b,
                (None, None) => {
                    self.source == other.source
                        && self.timestamp == other.timestamp
                        && self.static_ability == other.static_ability
                }
                _ => false,
            },
        }
    }
}
impl Eq for AbilityEffectOrigin {}
impl Hash for AbilityEffectOrigin {
    fn hash<H: Hasher>(&self, state: &mut H) {
        if let Some(id) = self.registration_id {
            0_u8.hash(state);
            id.hash(state);
        } else if let Some(parent) = &self.generated_by {
            1_u8.hash(state);
            parent.hash(state);
        } else {
            2_u8.hash(state);
            self.source.hash(state);
            self.timestamp.hash(state);
            self.static_ability.hash(state);
        }
    }
}
impl AbilityEffectOrigin {
    pub(crate) fn is_class_linked_exile_effect(effect: &ContinuousEffect) -> bool {
        class_linked_exile_root(effect).is_some()
    }
    pub(crate) fn is_source_class_level_effect(effect: &ContinuousEffect) -> bool {
        effect.source_type == super::EffectSourceType::StaticAbility
            && matches!(effect.applies_to, super::EffectTarget::Source)
            && matches!(effect.condition, Some(crate::ConditionExpr::SourceClassLevelAtLeast(_)))
            && matches!(effect.modification, super::Modification::AddAbilityGeneric(_))
    }
    pub(crate) fn linked_exile_parent(
        &self, host: ObjectId, pair: ironsmith_core::LinkedExilePair,
    ) -> Option<&AbilityOrigin> {
        if self.source != host || self.linked_exile_root_pair.map(|(member, _)| member) != Some(pair) { return None; }
        let parent = self.generated_by.as_ref()?;
        (parent.host == host).then_some(&parent.ability)
    }

    pub(crate) fn linked_exile_self_grant_owner(
        &self, host: ObjectId, pair: ironsmith_core::LinkedExilePair,
    ) -> Option<&crate::linked_exile::LinkedExileOwner> {
        self.linked_exile_self_grant_owner.as_deref()
            .filter(|owner| owner.host == host && owner.pair == pair)
    }

    pub(crate) fn defines_rules_text(&self) -> bool {
        self.replaces_rules_text
    }

    pub(crate) fn linked_exile_group(&self) -> Option<super::ContinuousEffectGroupId> {
        self.linked_exile_group
    }

    pub(crate) fn linked_exile_class_level(&self) -> Option<u32> {
        self.linked_exile_root_pair.map(|(_, level)| level)
    }

    /// The object whose effect granted the ability.
    pub fn source(&self) -> ObjectId {
        self.source
    }
    /// Timestamp of the effect that granted the ability.
    pub(crate) fn timestamp(&self) -> u64 {
        self.timestamp
    }
    /// The static ability of `source` that generated the effect, when a static
    /// ability (rather than a resolving spell or ability) generated it.
    pub fn static_ability(&self) -> Option<StaticAbilityInstanceId>
    {
        self.static_ability
    }
}
impl From<&ContinuousEffect> for AbilityEffectOrigin {
    fn from(effect: &ContinuousEffect) -> Self {
        Self {
            source: effect.source,
            replaces_rules_text: matches!(effect.modification,
                super::Modification::CopyOf { .. } | super::Modification::SetTextBox(_)),
            linked_exile_root_pair: class_linked_exile_root(effect),
            registration_id: effect.registration_id,
            // Registered layer parts of one resolving grant share a linked
            // acquisition, while ordinary ability occurrence identity stays distinct.
            linked_exile_group: effect.registration_id.and(effect.group),
            linked_exile_self_grant_owner: effect.linked_exile_self_grant_owner.clone(),
            generated_by: effect.originating_ability.clone(),
            timestamp: effect.timestamp,
            static_ability: effect
                .originating_static_ability
                .as_ref()
                .map(|ability| ability.instance_id()),
        }
    }
}

/// The immutable definition and exact generating occurrence must both prove
/// this one wrapper. Broad effect grants, other levels, and resolving effects
/// retain their own acquisition identity.
fn class_linked_exile_root(effect: &ContinuousEffect) -> Option<(ironsmith_core::LinkedExilePair, u32)> {
    use super::{EffectSourceType, EffectTarget, Modification};
    if effect.source_type != EffectSourceType::StaticAbility
        || !matches!(&effect.applies_to, EffectTarget::Source)
            && !matches!(&effect.applies_to, EffectTarget::Specific(id) if *id == effect.source)
    { return None; }
    let Some(crate::ConditionExpr::SourceClassLevelAtLeast(level)) = &effect.condition else { return None; };
    let Modification::AddAbilityGeneric(ability) = &effect.modification else { return None; };
    let crate::ability::AbilityKind::Static(reader) = &ability.kind else { return None; };
    let spec = reader.grant_spec()?;
    if !spec.requires_linked_exile_pair || spec.linked_exile_class_level != Some(*level) { return None; }
    Some((spec.linked_exile_pair?, *level))
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum AbilityOrigin {
    Printed(usize),
    /// Mana supplied intrinsically by the object's current basic land type.
    IntrinsicBasicLandMana(crate::types::Subtype),
    IntrinsicStartingCounters(ironsmith_core::IntrinsicStartingCounter),
    Temporary(crate::object::TemporaryAbilityOrigin),
    Counter {
        occurrence: crate::object::CounterAbilityOrigin,
        slot: usize,
    },
    Level {
        printed_face: Option<CardId>,
        parent: Box<AbilityOrigin>,
        tier: usize,
        slot: usize,
    },
    Effect {
        effect: AbilityEffectOrigin,
        slot: usize,
    },
    Borrowed {
        effect: AbilityEffectOrigin,
        source: ObjectId,
        origin: Box<AbilityOrigin>,
    },
}

impl AbilityOrigin {
    /// Acquisition identity shared by the abilities of one text box or
    /// grant. Slots identify readers within that acquisition, not a new choice.
    pub(crate) fn acquisition_origin(&self) -> Self {
        match self {
            Self::Printed(_) => Self::Printed(0),
            Self::Effect { effect, .. } => Self::Effect { effect: effect.clone(), slot: 0 },
            Self::Borrowed { effect, source, origin } => Self::Borrowed { effect: effect.clone(), source: *source, origin: Box::new(origin.acquisition_origin()) },
            Self::Level { printed_face, parent, tier, .. } => Self::Level { printed_face: *printed_face, parent: Box::new(parent.acquisition_origin()), tier: *tier, slot: 0 },
            Self::Counter { occurrence, .. } => Self::Counter { occurrence: occurrence.clone(), slot: 0 },
            other => other.clone(),
        }
    }

    /// CR 613.7a: the timestamp of the effect that created this ability, when
    /// an effect (copy, grant, borrowing) rather than the object's own text
    /// supplied it.
    pub(crate) fn creating_effect_timestamp(&self) -> Option<u64> {
        match self {
            Self::Effect { effect, .. } | Self::Borrowed { effect, .. } => Some(effect.timestamp()),
            Self::Temporary(origin) => origin.acquired_at(),
            Self::Level { parent, .. } => parent.creating_effect_timestamp(),
            _ => None,
        }
    }
    /// Copy and text-box replacement define the object's text. Ordinary
    /// grants, borrowed abilities, counters and intrinsic rules do not (612.3).
    pub(crate) fn is_rules_text(&self) -> bool {
        match self {
            Self::Printed(_) => true,
            Self::Effect { effect, .. } => effect.replaces_rules_text,
            Self::IntrinsicBasicLandMana(_) | Self::IntrinsicStartingCounters(_)
            | Self::Temporary(_) | Self::Counter { .. } | Self::Level { .. }
            | Self::Borrowed { .. } => false,
        }
    }

    /// Independent grants materialized before the layer loop. Text/copy
    /// replacement must not erase them; ordinary layer-six clearing still can.
    pub(crate) fn is_independent_early_grant(&self) -> bool {
        match self {
            Self::Temporary(_) | Self::Counter { .. } => true,
            Self::Level { parent, .. } => parent.is_independent_early_grant(),
            _ => false,
        }
    }

    /// Return the permanent whose effect supplied this ability, when the
    /// ability was granted by a continuous effect.
    pub(crate) fn effect_source(&self) -> Option<ObjectId> {
        match self {
            Self::Printed(_) | Self::IntrinsicBasicLandMana(_) | Self::IntrinsicStartingCounters(_) | Self::Temporary(_) | Self::Counter { .. } | Self::Level { .. } => {
                None
            }
            Self::Effect { effect, .. } => Some(effect.source),
            Self::Borrowed { effect, .. } => Some(effect.source),
        }
    }

    /// The object whose effect granted this ability to the object that has
    /// it ("Equipped creature has '...'"), which the ability's own text may
    /// name. A borrowed ability keeps the grantor of the ability it copies.
    pub(crate) fn granting_source(&self) -> Option<ObjectId> {
        match self {
            Self::Printed(_) | Self::IntrinsicBasicLandMana(_) | Self::IntrinsicStartingCounters(_) | Self::Temporary(_) | Self::Counter { .. } | Self::Level { .. } => {
                None
            }
            Self::Effect { effect, .. } => Some(effect.source),
            Self::Borrowed { origin, .. } => origin.granting_source(),
        }
    }
}

/// One completed trigger-acquisition binding: `bound` is `source` after
/// `bind_ability` ran for `host` over `origins`.
struct BoundDefinitions {
    source: std::sync::Arc<Vec<Ability>>,
    host: Option<ObjectId>,
    origins: std::sync::Arc<Vec<AbilityOrigin>>,
    bound: std::sync::Arc<Vec<Ability>>,
}

const BOUND_DEFINITIONS_CAPACITY: usize = 256;

thread_local! {
    static BOUND_DEFINITIONS: std::cell::RefCell<std::collections::VecDeque<BoundDefinitions>> =
        const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
}

#[derive(Debug, Clone)]
struct AbilityEffectState {
    effect: Option<AbilityEffectOrigin>,
    next_slot: usize,
}

/// Mutations preserve the origin paired with each definition. There is no
/// DerefMut: raw Vec edits must not silently detach an ability from its origin.
#[derive(Debug, Clone, Default)]
pub struct CalculatedAbilities {
    /// Most recent layer effect applied that removed the object's casting abilities.
    pub(crate) casting_ability_loss: Option<u64>,
    definitions: SharedVec<Ability>,
    // Shared: a characteristics copy is taken per object per layer, and
    // origins change only when the ability list does.
    origins: std::sync::Arc<Vec<AbilityOrigin>>,
    host: Option<ObjectId>,
    effect_state: Option<Box<AbilityEffectState>>,
}
impl CalculatedAbilities {
    /// Bind definition stamps before the first trigger can read history. A
    /// collection made without a host remains unproven for active text edits.
    pub(crate) fn bind_host(&mut self, host: ObjectId) {
        self.host = Some(host);
        self.bind_trigger_acquisitions();
    }
    fn bind_trigger_acquisitions(&mut self) {
        if self.definitions.iter().any(|ability| matches!(&ability.kind,
            crate::ability::AbilityKind::Triggered(triggered)
                if triggered.effects.retained_trigger_definition().is_some()))
        {
            let host = self.host;
            // Binding writes a value that depends only on the definitions,
            // the host and the origins. When every ability already holds that
            // value there is nothing to write, and the shared list is kept.
            let already_bound = self
                .definitions
                .iter()
                .zip(self.origins.iter())
                .all(|(ability, origin)| {
                    crate::triggers::acquisition::ability_is_bound(ability, host, origin)
                });
            if already_bound {
                return;
            }
            // The same printed list is bound for the same host and origins on
            // every recalculation of an object. Reuse that result instead of
            // copying every ability again. The entry keeps the source list
            // alive, so its address cannot be reused by different abilities.
            let source = self.definitions.shared();
            let reused = BOUND_DEFINITIONS.with(|cache| {
                cache.borrow().iter().find_map(|entry| {
                    (std::sync::Arc::ptr_eq(&entry.source, &source)
                        && entry.host == host
                        && (std::sync::Arc::ptr_eq(&entry.origins, &self.origins)
                            || *entry.origins == *self.origins))
                        .then(|| entry.bound.clone())
                })
            });
            if let Some(bound) = reused {
                self.definitions = bound.into();
                return;
            }
            for (ability, origin) in self.definitions.iter_mut().zip(self.origins.iter()) {
                crate::triggers::acquisition::bind_ability(ability, self.host, origin);
            }
            BOUND_DEFINITIONS.with(|cache| {
                let mut cache = cache.borrow_mut();
                if cache.len() >= BOUND_DEFINITIONS_CAPACITY {
                    cache.pop_front();
                }
                cache.push_back(BoundDefinitions {
                    source,
                    host,
                    origins: self.origins.clone(),
                    bound: self.definitions.shared(),
                });
            });
        }
    }
    pub(super) fn replace_with_origin(
        &mut self,
        abilities: Vec<Ability>,
        effect: Option<AbilityEffectOrigin>,
    ) {
        self.definitions = abilities.into();
        self.rebind_origin(effect);
    }
    pub fn origin(&self, index: usize) -> Option<&AbilityOrigin> {
        self.origins.get(index)
    }
    /// Copies and text-box replacements supply the card's own rules. Only
    /// additional grants can require extra space in the inspector.
    pub fn has_granted_abilities(&self) -> bool {
        self.origins.iter().any(|origin| match origin {
            AbilityOrigin::Effect { .. } => !origin.is_rules_text(),
            AbilityOrigin::Borrowed { .. }
            | AbilityOrigin::Temporary(_)
            | AbilityOrigin::Counter { .. } => true,
            _ => false,
        })
    }
    /// The effect whose text box these abilities were last replaced from.
    pub(super) fn current_effect_origin(&self) -> Option<AbilityEffectOrigin> {
        self.effect_state.as_ref().and_then(|s| s.effect.clone())
    }
    pub fn begin_effect(&mut self, effect: &ContinuousEffect) {
        self.effect_state = Some(Box::new(AbilityEffectState {
            effect: Some(effect.into()),
            next_slot: 0,
        }));
    }
    pub fn rebind(&mut self, effect: &ContinuousEffect) {
        self.rebind_origin(Some(effect.into()));
    }
    pub(super) fn rebind_origin(&mut self, effect: Option<AbilityEffectOrigin>) {
        self.origins = (0..self.len())
            .map(|slot| match &effect {
                Some(effect) => AbilityOrigin::Effect {
                    effect: effect.clone(),
                    slot,
                },
                None => AbilityOrigin::Printed(slot),
            })
            .collect::<Vec<_>>()
            .into();
        let next_slot = self.len();
        self.effect_state = effect.map(|e| {
            Box::new(AbilityEffectState {
                effect: Some(e),
                next_slot,
            })
        });
        self.bind_trigger_acquisitions();
    }
    pub fn push(&mut self, ability: Ability) {
        let origin = match self.effect_state.as_deref_mut() {
            Some(state) => match &state.effect {
                Some(effect) => {
                    let slot = state.next_slot;
                    state.next_slot += 1;
                    AbilityOrigin::Effect {
                        effect: effect.clone(),
                        slot,
                    }
                }
                None => AbilityOrigin::Printed(self.len()),
            },
            None => AbilityOrigin::Printed(self.len()),
        };
        self.push_with_origin(ability, origin);
    }
    /// A basic land's intrinsic tap ability has no host-dependent trigger
    /// or printed origin. Share just the two lists in that common case.
    /// The host, layer cursor and casting ability loss belong to this land.
    pub(super) fn supply_basic_land_mana(&mut self, subtype: crate::types::Subtype) {
        use crate::types::Subtype;
        let _ = ();

        type Lists = (SharedVec<Ability>, Arc<Vec<AbilityOrigin>>);
        thread_local! {
            static BASIC: [std::cell::OnceCell<Lists>; 5] = const {
                [
                    std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(),
                ]
            };
        }
        let index = match subtype {
            Subtype::Plains => 0,
            Subtype::Island => 1,
            Subtype::Swamp => 2,
            Subtype::Mountain => 3,
            Subtype::Forest => 4,
            _ => return,
        };
        let origin = AbilityOrigin::IntrinsicBasicLandMana(subtype);
        let ability = || Ability::basic_land_mana(subtype).expect("basic land type has mana");
        if self.definitions.is_empty() && self.origins.is_empty() {
            let (definitions, origins) = BASIC.with(|slots| {
                let (d, o) = slots[index]
                    .get_or_init(|| (vec![ability()].into(), Arc::new(vec![origin])));
                (d.clone(), o.clone())
            });
            self.definitions = definitions;
            self.origins = origins;
        } else if !(0..self.definitions.len()).any(|slot| self.origin(slot) == Some(&origin)) {
            // Equal printed or granted mana remains a separate occurrence.
            let cached = BASIC.with(|slots| {
                let (d, _) = slots[index]
                    .get_or_init(|| (vec![ability()].into(), Arc::new(vec![origin.clone()])));
                d.as_slice()[0].clone()
            });
            debug_assert!(!matches!(cached.kind, crate::ability::AbilityKind::Triggered(_)));
            self.definitions.push(cached);
            std::sync::Arc::make_mut(&mut self.origins).push(origin);
        }
    }

    /// Supply intrinsic basic-land mana abilities for the bitmask of
    /// `[Plains, Island, Swamp, Mountain, Forest]` subtypes present on a land.
    /// When the land has no existing abilities, shares a single cached pair of
    /// lists for that mask instead of pushing and cloning up to five times.
    pub(super) fn supply_basic_land_mana_mask(&mut self, mask: u8) {
        use crate::types::Subtype;
        const BASIC_TYPES: [Subtype; 5] = [
            Subtype::Plains,
            Subtype::Island,
            Subtype::Swamp,
            Subtype::Mountain,
            Subtype::Forest,
        ];
        if mask == 0 {
            return;
        }
        type Lists = (SharedVec<Ability>, Arc<Vec<AbilityOrigin>>);
        thread_local! {
            static BASIC_MASKS: [std::cell::OnceCell<Lists>; 32] = const {
                [
                    std::cell::OnceCell::new(), std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(), std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(), std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(), std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(), std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(), std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(), std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(), std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(), std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(), std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(), std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(), std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(), std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(), std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(), std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(), std::cell::OnceCell::new(),
                ]
            };
        }
        if self.definitions.is_empty() && self.origins.is_empty() {
            let (definitions, origins) = BASIC_MASKS.with(|slots| {
                let (d, o) = slots[(mask & 0x1f) as usize].get_or_init(|| {
                    let mut defs = Vec::with_capacity(mask.count_ones() as usize);
                    let mut origs = Vec::with_capacity(mask.count_ones() as usize);
                    for (bit, subtype) in BASIC_TYPES.into_iter().enumerate() {
                        if (mask & (1 << bit)) != 0 {
                            defs.push(
                                Ability::basic_land_mana(subtype)
                                    .expect("basic land type has mana"),
                            );
                            origs.push(AbilityOrigin::IntrinsicBasicLandMana(subtype));
                        }
                    }
                    (defs.into(), Arc::new(origs))
                });
                (d.clone(), o.clone())
            });
            self.definitions = definitions;
            self.origins = origins;
            return;
        }
        let mut to_add = 0u8;
        for (bit, subtype) in BASIC_TYPES.into_iter().enumerate() {
            if (mask & (1 << bit)) != 0 {
                let origin = AbilityOrigin::IntrinsicBasicLandMana(subtype);
                if !(0..self.definitions.len()).any(|slot| self.origin(slot) == Some(&origin)) {
                    to_add |= 1 << bit;
                }
            }
        }
        if to_add == 0 {
            return;
        }
        BASIC_MASKS.with(|slots| {
            let (d, o) = slots[(to_add & 0x1f) as usize].get_or_init(|| {
                let mut defs = Vec::with_capacity(to_add.count_ones() as usize);
                let mut origs = Vec::with_capacity(to_add.count_ones() as usize);
                for (bit, subtype) in BASIC_TYPES.into_iter().enumerate() {
                    if (to_add & (1 << bit)) != 0 {
                        defs.push(
                            Ability::basic_land_mana(subtype)
                                .expect("basic land type has mana"),
                        );
                        origs.push(AbilityOrigin::IntrinsicBasicLandMana(subtype));
                    }
                }
                (defs.into(), Arc::new(origs))
            });
            let origins = std::sync::Arc::make_mut(&mut self.origins);
            for (ability, origin) in d.as_slice().iter().zip(o.iter()) {
                self.definitions.push(ability.clone());
                origins.push(origin.clone());
            }
        });
    }

    pub fn push_with_origin(&mut self, mut ability: Ability, origin: AbilityOrigin) {
        crate::triggers::acquisition::bind_ability(&mut ability, self.host, &origin);
        self.definitions.push(ability);
        std::sync::Arc::make_mut(&mut self.origins).push(origin);
    }
    pub fn retain(&mut self, mut predicate: impl FnMut(&Ability) -> bool) {
        self.retain_with_origin(|ability, _| predicate(ability));
    }
    pub(crate) fn retain_with_origin(&mut self, mut predicate: impl FnMut(&Ability, &AbilityOrigin) -> bool) {
        let origins = &self.origins;
        let mut retained = Vec::new();
        let mut index = 0;
        self.definitions.retain(|ability| {
            let keep = predicate(ability, &origins[index]);
            if keep {
                retained.push(origins[index].clone());
            }
            index += 1;
            keep
        });
        self.origins = std::sync::Arc::new(retained);
    }
    /// Transform definitions atomically while keeping every acquisition and
    /// generating occurrence paired with its original slot.
    pub(crate) fn try_map_rules_text<E>(
        &mut self,
        mut map: impl FnMut(&AbilityOrigin, &Ability) -> Result<Ability, E>,
    ) -> Result<(), E> {
        let mut definitions = self.definitions.to_vec();
        for (definition, origin) in definitions.iter_mut().zip(self.origins.iter()) {
            if origin.is_rules_text() {
                *definition = map(origin, definition)?;
            }
        }
        self.definitions = definitions.into();
        Ok(())
    }

    pub fn clear(&mut self) {
        self.definitions.clear();
        self.origins = Default::default();
    }
    pub fn as_slice(&self) -> &[Ability] {
        self.definitions.as_slice()
    }
    pub fn shared(&self) -> Arc<Vec<Ability>> {
        self.definitions.shared()
    }
    /// The origin of every ability slot, shared when the list holds exactly
    /// one origin per slot.
    pub fn shared_slot_origins(&self) -> Option<Arc<Vec<AbilityOrigin>>> {
        (self.origins.len() == self.definitions.len()).then(|| Arc::clone(&self.origins))
    }
    /// Expand shorthand in place in the derived ability list, preserving the
    /// printed or granted origin and the order of neighboring abilities.
    pub(crate) fn expand_color_variants(&mut self, colors: crate::color::ColorSet) -> bool {
        use crate::ability::AbilityKind;
        let mut expanded = None;
        for (slot, ability) in self.definitions.iter().enumerate() {
            let variants = match &ability.kind {
                AbilityKind::Static(keyword) => keyword.individual_color_variants(colors),
                _ => None,
            };
            if let Some(variants) = variants {
                let (definitions, origins) = expanded.get_or_insert_with(|| {
                    (
                        self.definitions[..slot].to_vec(),
                        self.origins[..slot].to_vec(),
                    )
                });
                for variant in variants {
                    let mut concrete = ability.clone();
                    concrete.kind = AbilityKind::Static(variant.clone());
                    definitions.push(concrete);
                    origins.push(self.origins[slot].clone());
                }
            } else if let Some((definitions, origins)) = &mut expanded {
                definitions.push(ability.clone());
                origins.push(self.origins[slot].clone());
            }
        }
        if let Some((definitions, origins)) = expanded {
            self.definitions = definitions.into();
            self.origins = origins.into();
            return true;
        }
        false
    }

    pub fn to_vec(&self) -> Vec<Ability> {
        self.definitions.to_vec()
    }
    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, Ability> {
        self.definitions.iter_mut()
    }
}
impl std::ops::Deref for CalculatedAbilities {
    type Target = [Ability];
    fn deref(&self) -> &[Ability] {
        self.as_slice()
    }
}
impl From<SharedVec<Ability>> for CalculatedAbilities {
    fn from(definitions: SharedVec<Ability>) -> Self {
        // Printed origins carry only a slot index. The first grant or
        // text edit detaches this vector before writing host-specific data.
        fn printed(len: usize) -> Arc<Vec<AbilityOrigin>> {
            Arc::new((0..len).map(AbilityOrigin::Printed).collect())
        }
        thread_local! {
            static PRINTED: [std::cell::OnceCell<Arc<Vec<AbilityOrigin>>>; 9] = const {
                [
                    std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(),
                    std::cell::OnceCell::new(),
                ]
            };
        }
        let origins = if definitions.len() < 9 {
            PRINTED.with(|slots| slots[definitions.len()].get_or_init(|| printed(definitions.len())).clone())
        } else {
            printed(definitions.len())
        };
        let mut abilities = Self {
            casting_ability_loss: None,
            definitions,
            origins,
            host: None,
            effect_state: None,
        };
        abilities.bind_trigger_acquisitions();
        abilities
    }
}
impl From<Vec<Ability>> for CalculatedAbilities {
    fn from(value: Vec<Ability>) -> Self {
        Self::from(SharedVec::from(value))
    }
}
impl From<Arc<Vec<Ability>>> for CalculatedAbilities {
    fn from(value: Arc<Vec<Ability>>) -> Self {
        Self::from(SharedVec::from(value))
    }
}
impl<'a> IntoIterator for &'a CalculatedAbilities {
    type Item = &'a Ability;
    type IntoIter = std::slice::Iter<'a, Ability>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
impl<'a> IntoIterator for &'a mut CalculatedAbilities {
    type Item = &'a mut Ability;
    type IntoIter = std::slice::IterMut<'a, Ability>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}
impl IntoIterator for CalculatedAbilities {
    type Item = Ability;
    type IntoIter = std::vec::IntoIter<Ability>;
    fn into_iter(self) -> Self::IntoIter {
        self.to_vec().into_iter()
    }
}

impl From<CalculatedAbilities> for Vec<Ability> {
    fn from(value: CalculatedAbilities) -> Self {
        value.to_vec()
    }
}

// Characteristic/template comparisons compare definitions. Activation-history
// lookup explicitly compares AbilityOrigin instead.
impl PartialEq for CalculatedAbilities {
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}
impl PartialEq<Vec<Ability>> for CalculatedAbilities {
    fn eq(&self, other: &Vec<Ability>) -> bool {
        self.as_slice() == other.as_slice()
    }
}
impl<const N: usize> PartialEq<[Ability; N]> for CalculatedAbilities {
    fn eq(&self, other: &[Ability; N]) -> bool {
        self.as_slice() == other
    }
}

#[cfg(test)]
mod registered_origin_tests {
    use super::*;
    #[test]
    fn printed_slot_origins_are_shared_until_a_grant() {
        let flying = Ability::static_ability(crate::static_abilities::StaticAbility::flying());
        let a = CalculatedAbilities::from(vec![flying.clone()]);
        let mut b = CalculatedAbilities::from(vec![flying.clone()]);
        assert!(Arc::ptr_eq(&a.origins, &b.origins));
        b.push_with_origin(flying.clone(), AbilityOrigin::Printed(7));
        assert_eq!(a.origins.as_slice(), &[AbilityOrigin::Printed(0)]);
        assert_eq!(b.origin(1), Some(&AbilityOrigin::Printed(7)));
        let large = CalculatedAbilities::from(vec![flying; 12]);
        assert_eq!(large.origin(11), Some(&AbilityOrigin::Printed(11)));
    }

    #[test]
    fn registered_origin_survives_retarget_and_mutable_metadata() {
        let mut manager = crate::continuous::ContinuousEffectManager::new();
        let source = ObjectId::from_raw(1); let other = ObjectId::from_raw(2);
        let player = crate::ids::PlayerId::from_index(0);
        let mut descriptor = ContinuousEffect::from_resolution(source, player, vec![source],
            crate::continuous::Modification::AddAbility(crate::static_abilities::StaticAbility::flying()));
        descriptor.timestamp = 7;
        let id = manager.add_effect(descriptor.clone());
        let original = AbilityEffectOrigin::from(&manager.effects()[0]);
        manager.retarget_sticker(id, other);
        let moved = AbilityEffectOrigin::from(&manager.effects()[0]);
        assert_eq!(original, moved);
        let mut changed = manager.effects()[0].clone();
        changed.timestamp = 99; changed.controller = crate::ids::PlayerId::from_index(1);
        changed.originating_static_ability = Some(crate::static_abilities::StaticAbility::haste());
        let changed = AbilityEffectOrigin::from(&changed);
        assert_eq!(original, changed);
        assert!(std::collections::HashSet::from([original]).contains(&changed));
        let independent = manager.add_effect(descriptor);
        assert_ne!(id, independent);
        assert_ne!(moved, AbilityEffectOrigin::from(&manager.effects()[1]));
    }
}
