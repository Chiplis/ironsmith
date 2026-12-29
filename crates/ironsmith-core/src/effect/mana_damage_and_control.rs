use crate::tag::TagKeyWalk;

use super::*;

#[cfg(feature = "serde")]
fn serialized_bool_is_false(value: &bool) -> bool { !*value }

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct AddManaOfChosenColorEffect {
    pub amount: Value,
    pub player: PlayerFilter,
    pub fixed_option: Option<crate::color::Color>,
}

impl AddManaOfChosenColorEffect {
    pub fn new(amount: impl Into<Value>, player: PlayerFilter) -> Self {
        Self {
            amount: amount.into(),
            player,
            fixed_option: None,
        }
    }

    pub fn with_fixed_option(
        amount: impl Into<Value>,
        player: PlayerFilter,
        fixed: crate::color::Color,
    ) -> Self {
        Self {
            amount: amount.into(),
            player,
            fixed_option: Some(fixed),
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct AddManaOfImprintedColorsEffect;

impl AddManaOfImprintedColorsEffect {
    pub fn new() -> Self {
        Self
    }
}

impl Default for AddManaOfImprintedColorsEffect {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct AddManaOfColorsAmongEffect {
    pub filter: ObjectFilter,
    pub player: PlayerFilter,
}

impl AddManaOfColorsAmongEffect {
    pub fn new(filter: ObjectFilter, player: PlayerFilter) -> Self {
        Self { filter, player }
    }

    pub fn you(filter: ObjectFilter) -> Self {
        Self::new(filter, PlayerFilter::You)
    }
}

/// "Add mana equal to enchanted permanent's mana cost" (Elemental
/// Resonance): one mana per mana symbol of the first object matching
/// `filter`. A colored symbol adds that color, generic N adds N colorless, a
/// Phyrexian symbol adds its color, X adds nothing, and a hybrid symbol adds
/// one of its halves chosen by the player (CR 107.4, 107.4e-f).
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct AddManaEqualToManaCostEffect {
    pub filter: ObjectFilter,
    pub player: PlayerFilter,
    /// "For each colored mana symbol in <card>'s mana cost, add one mana of
    /// that color" (Charmed Pendant): only colored symbols add mana (one of
    /// that color; a hybrid symbol's colored halves are the choices).
    /// Appended with a serde default.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "std::ops::Not::not")
    )]
    pub colored_symbols_only: bool,
}

/// "you add the mana lost this way" (Drain Power): adds exactly the unspent
/// mana a preceding lose-all-unspent-mana instruction removed, by type.
/// `amount` is that producer's mana-lost metric
/// (`Value::PriorEffectMetric` with `PriorEffectAction::ManaLost`); it names
/// the producer, and its events supply the types.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct AddManaLostThisWayEffect {
    pub amount: Value,
    pub player: PlayerFilter,
}

impl AddManaLostThisWayEffect {
    pub fn new(amount: Value, player: PlayerFilter) -> Self {
        Self { amount, player }
    }
}

impl AddManaEqualToManaCostEffect {
    pub fn new(filter: ObjectFilter, player: PlayerFilter) -> Self {
        Self {
            filter,
            player,
            colored_symbols_only: false,
        }
    }

    pub fn with_colored_symbols_only(mut self, colored_symbols_only: bool) -> Self {
        self.colored_symbols_only = colored_symbols_only;
        self
    }
}

/// Adds exactly one mana whose color is chosen from the colors of objects
/// matching `filter`.
///
/// This is distinct from [`AddManaOfColorsAmongEffect`], which adds one mana
/// of *each* represented color.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct AddOneManaOfAnyColorAmongEffect {
    pub filter: ObjectFilter,
    pub player: PlayerFilter,
    /// Preserve the authored two-step surface "Choose a color of ... Add one
    /// mana of that color" while executing the same restricted color choice.
    pub choose_color_of_object_surface: bool,
}

impl AddOneManaOfAnyColorAmongEffect {
    pub fn new(filter: ObjectFilter, player: PlayerFilter) -> Self {
        Self {
            filter,
            player,
            choose_color_of_object_surface: false,
        }
    }

    pub fn you(filter: ObjectFilter) -> Self {
        Self::new(filter, PlayerFilter::You)
    }

    pub fn with_choose_color_of_object_surface(mut self, enabled: bool) -> Self {
        self.choose_color_of_object_surface = enabled;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct AddScaledManaEffect {
    pub mana: Vec<crate::mana::ManaSymbol>,
    pub amount: Value,
    pub player: PlayerFilter,
}

impl AddScaledManaEffect {
    pub fn new(mana: Vec<crate::mana::ManaSymbol>, amount: Value, player: PlayerFilter) -> Self {
        Self {
            mana,
            amount,
            player,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct PayEnergyEffect {
    pub amount: Value,
    pub player: ChooseSpec,
}

impl PayEnergyEffect {
    pub fn new(amount: impl Into<Value>, player: ChooseSpec) -> Self {
        Self {
            amount: amount.into(),
            player,
        }
    }

    /// The energy you pay, as printed: "{E}{E}", or "six {E}" past five.
    pub fn paid_energy_surface(&self) -> Option<String> {
        if !matches!(self.player, ChooseSpec::Player(PlayerFilter::You)) {
            return None;
        }
        let Value::Fixed(amount) = self.amount else { return None };
        if amount > 5 {
            let amount_text = u32::try_from(amount)
                .ok()
                .and_then(crate::cardinal_word)
                .unwrap_or_else(|| amount.to_string());
            return Some(format!("{amount_text} {{E}}"));
        }
        Some((0..amount.max(0)).map(|_| "{E}").collect())
    }
}

/// A fixed life payment made by a player while an effect resolves.
///
/// This is deliberately distinct from [`LoseLifeEffect`]: paying life is only
/// legal when the player has enough life and no rule or effect forbids the
/// payment, while ordinary life loss can reduce a player below zero.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct PayLifeEffect {
    pub amount: Value,
    pub player: ChooseSpec,
}

impl PayLifeEffect {
    pub fn new(amount: impl Into<Value>, player: ChooseSpec) -> Self {
        Self {
            amount: amount.into(),
            player,
        }
    }

    pub fn with_filter(amount: impl Into<Value>, player: PlayerFilter) -> Self {
        Self::new(amount, ChooseSpec::Player(player))
    }

    pub fn you(amount: impl Into<Value>) -> Self {
        Self::with_filter(amount, PlayerFilter::You)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct PayAnyEnergyEffect {
    pub player: ChooseSpec,
    pub min_amount: u32,
}

impl PayAnyEnergyEffect {
    pub fn new(player: ChooseSpec, min_amount: u32) -> Self {
        Self { player, min_amount }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct PayAnyLifeEffect {
    pub player: ChooseSpec,
    pub min_amount: u32,
    #[cfg_attr(feature = "serde", serde(default))]
    pub maximum: Option<Value>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub source_owned: bool,
}

impl PayAnyLifeEffect {
    pub fn new(player: ChooseSpec, min_amount: u32) -> Self {
        Self { player, min_amount, maximum: None, source_owned: false }
    }
    pub fn with_maximum(mut self, maximum: Value) -> Self {
        self.maximum = Some(maximum);
        self
    }
    pub fn with_source_retention(mut self) -> Self {
        self.source_owned = true;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "consult stop rules retain typed values without an extra allocation"
)]
#[derive(TagKeyWalk, Hash)]
pub enum ConsultTopOfLibraryStopRule {
    FirstMatch,
    MatchCount(Value),
    TotalManaValue(Value),
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct DestroyEffect {
    pub spec: ChooseSpec,
    pub target: ChooseSpec,
    pub no_regen: bool,
}

impl DestroyEffect {
    pub fn with_spec(target: ChooseSpec) -> Self {
        Self {
            spec: target.clone(),
            target,
            no_regen: false,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct DestroyNoRegenerationEffect {
    pub filter: Option<ObjectFilter>,
    pub target: Option<ChooseSpec>,
    pub creature_destroyed_this_way_surface: bool,
    /// "The creature can't be regenerated." (Mephitic Ooze).
    #[cfg_attr(feature = "serde", serde(default))]
    pub definite_noun_rider_surface: bool,
    /// "destroy target Knight and it can't be regenerated" (Knight of the
    /// Mists): the rider is coordinated into the destroy clause.
    #[cfg_attr(feature = "serde", serde(default))]
    pub coordinated_rider_surface: bool,
}

impl DestroyNoRegenerationEffect {
    pub fn all(filter: ObjectFilter) -> Self {
        Self {
            filter: Some(filter),
            target: None,
            creature_destroyed_this_way_surface: false,
            definite_noun_rider_surface: false,
            coordinated_rider_surface: false,
        }
    }

    pub fn with_spec(target: ChooseSpec) -> Self {
        Self {
            filter: None,
            target: Some(target),
            creature_destroyed_this_way_surface: false,
            definite_noun_rider_surface: false,
            coordinated_rider_surface: false,
        }
    }

    pub fn with_creature_destroyed_this_way_surface(mut self, present: bool) -> Self {
        self.creature_destroyed_this_way_surface = present;
        self
    }

    pub fn with_definite_noun_rider_surface(mut self, present: bool) -> Self {
        self.definite_noun_rider_surface = present;
        self
    }

    pub fn with_coordinated_rider_surface(mut self, present: bool) -> Self {
        self.coordinated_rider_surface = present;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct SacrificeEffect {
    pub filter: ObjectFilter,
    pub count: i32,
    pub event_object_tags: Vec<TagKey>,
    pub event_source_tags: Vec<TagKey>,
}

impl SacrificeEffect {
    pub fn with_event_object_tag(mut self, tag: impl Into<TagKey>) -> Self {
        self.event_object_tags.push(tag.into());
        self
    }

    pub fn with_event_source_tag(mut self, tag: impl Into<TagKey>) -> Self {
        self.event_source_tags.push(tag.into());
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct DiscardEffect {
    pub count: Value,
    pub player: PlayerFilter,
    pub random: bool,
    pub any_number: bool,
    pub card_filter: Option<ObjectFilter>,
    pub tag: Option<crate::tag::TagKey>,
}

impl DiscardEffect {
    pub fn new_with_filter(
        count: impl Into<Value>,
        player: PlayerFilter,
        random: bool,
        card_filter: Option<ObjectFilter>,
    ) -> Self {
        Self {
            count: count.into(),
            player,
            random,
            any_number: false,
            card_filter,
            tag: None,
        }
    }

    pub fn with_any_number(mut self, any_number: bool) -> Self {
        self.any_number = any_number;
        self
    }

    pub fn with_tag(mut self, tag: impl Into<crate::tag::TagKey>) -> Self {
        self.tag = Some(tag.into());
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
/// Remove counters from the source permanent, including variable counter costs.
pub struct RemoveAnyCountersFromSourceEffect {
    /// Optional counter type restriction.
    pub counter_type: Option<crate::counter::CounterType>,
    /// Whether display should use `X` instead of `any number`.
    pub display_x: bool,
    /// Whether this cost must remove every available matching counter.
    pub remove_all: bool,
}

impl RemoveAnyCountersFromSourceEffect {
    pub fn any_number(counter_type: Option<crate::counter::CounterType>) -> Self {
        Self {
            counter_type,
            display_x: false,
            remove_all: false,
        }
    }

    pub fn x(counter_type: Option<crate::counter::CounterType>) -> Self {
        Self {
            counter_type,
            display_x: true,
            remove_all: false,
        }
    }

    pub fn all(counter_type: Option<crate::counter::CounterType>) -> Self {
        Self {
            counter_type,
            display_x: false,
            remove_all: true,
        }
    }

    pub fn cost_display(&self) -> String {
        let amount_text = if self.remove_all {
            "all"
        } else if self.display_x {
            "X"
        } else {
            "any number of"
        };
        match self.counter_type {
            Some(counter_type) => format!(
                "Remove {amount_text} {} counters from this source",
                counter_type.description(),
            ),
            None => format!("Remove {amount_text} counters from this source"),
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk)]
pub enum DamageDistributionMode {
    /// The casting player assigns the total among the announced targets.
    #[default]
    Chosen,
    /// Every announced target receives the same rounded-down share.
    EvenRoundedDown,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct DealDistributedDamageEffect {
    pub amount: Value,
    pub target: ChooseSpec,
    pub source: ChooseSpec,
    pub chooser: PlayerFilter,
    pub distribution: DamageDistributionMode,
}

impl DealDistributedDamageEffect {
    pub fn new(amount: Value, target: ChooseSpec) -> Self {
        Self {
            amount,
            target,
            source: ChooseSpec::Source,
            chooser: PlayerFilter::You,
            distribution: DamageDistributionMode::Chosen,
        }
    }

    pub fn with_source(mut self, source: ChooseSpec) -> Self {
        self.source = source;
        self
    }

    pub fn with_chooser(mut self, chooser: PlayerFilter) -> Self {
        self.chooser = chooser;
        self
    }

    pub fn with_distribution(mut self, distribution: DamageDistributionMode) -> Self {
        self.distribution = distribution;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ForEachCounterKindPutOrRemoveEffect {
    pub target: ChooseSpec,
    /// Optional object set whose counters define the distinct counter kinds.
    /// When absent, `target` is both the source and destination set.
    pub counter_source: Option<ChooseSpec>,
    pub all_kinds: bool,
    pub fixed_counter_type: Option<crate::counter::CounterType>,
    pub optional_action: bool,
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub alternative_put_counter: Option<crate::counter::CounterType>,
    /// Put one counter without offering the ordinary put-or-remove choice.
    pub put_only: bool,
    /// Choose one object from `target` independently for every counter kind.
    pub choose_target_per_kind: bool,
}

impl ForEachCounterKindPutOrRemoveEffect {
    pub fn new(target: ChooseSpec) -> Self {
        Self {
            target,
            counter_source: None,
            all_kinds: true,
            fixed_counter_type: None,
            optional_action: false,
            put_only: false,
            alternative_put_counter: None,
            choose_target_per_kind: false,
        }
    }

    pub fn one_kind(target: ChooseSpec) -> Self {
        Self {
            target,
            counter_source: None,
            all_kinds: false,
            fixed_counter_type: None,
            optional_action: false,
            put_only: false,
            alternative_put_counter: None,
            choose_target_per_kind: false,
        }
    }

    pub fn fixed_counter_type(
        target: ChooseSpec,
        counter_type: crate::counter::CounterType,
        optional_action: bool,
    ) -> Self {
        Self {
            target,
            counter_source: None,
            all_kinds: false,
            fixed_counter_type: Some(counter_type),
            optional_action,
            put_only: false,
            alternative_put_counter: None,
            choose_target_per_kind: false,
        }
    }

    pub fn put_each_kind_from(counter_source: ChooseSpec, target: ChooseSpec) -> Self {
        Self {
            target,
            counter_source: Some(counter_source),
            all_kinds: true,
            fixed_counter_type: None,
            optional_action: false,
            put_only: true,
            alternative_put_counter: None,
            choose_target_per_kind: true,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct PutCounterOfChosenKindEffect {
    pub target: ChooseSpec,
}

impl PutCounterOfChosenKindEffect {
    pub fn new(target: ChooseSpec) -> Self {
        Self { target }
    }
}

/// How long an effect keeps a permanent phased out.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk)]
pub enum PhaseOutDuration {
    /// The normal phasing rule: phase in during its controller's next untap step.
    #[default]
    UntilNextUntap,
    /// Keep it phased out until the ability source leaves the battlefield.
    UntilSourceLeaves,
    /// As `UntilSourceLeaves`, and it is tapped as it phases in this way
    /// ("Tap that creature as it phases in this way." Oubliette).
    UntilSourceLeavesThenTapped,
    /// "It can't phase in for as long as this artifact remains tapped. When
    /// this artifact becomes untapped or leaves the battlefield, that
    /// permanent phases in." (The Pandorica)
    #[cfg_attr(feature = "serde", serde(rename = "UntilSourceUntapsOrLeaves"))]
    WhileSourceTappedWithReturnTrigger,
    /// "phases out until you roll a 3 or less while rolling to visit your
    /// Attractions" (Ferris Wheel): held phased out until the effect's
    /// controller's visit roll (CR 701.52a) is at most this result.
    UntilVisitRollAtMost(u32),
    /// Keep phased out until the effect controller completes their nth spell cast in a turn.
    UntilControllerCastsNthSpellInTurn(u32),
    /// Phase in as the current turn's until-end-of-turn durations expire.
    /// Appended; every existing serialized discriminant remains unchanged.
    UntilEndOfTurn,
    /// A single CR 610.4 instruction with untapping or departure as its deadline.
    /// The older wire value above describes an explicit delayed triggered ability.
    #[cfg_attr(feature = "serde", serde(rename = "UntilSourceUntapsOrLeavesEvent"))]
    UntilSourceUntapsOrLeaves,
}

impl PhaseOutDuration {
    /// Whether the permanent is held phased out until the source leaves.
    pub fn is_until_source_leaves(self) -> bool {
        matches!(
            self,
            Self::UntilSourceLeaves
                | Self::UntilSourceLeavesThenTapped
                | Self::UntilSourceUntapsOrLeaves
        )
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct PhaseOutEffect {
    pub target: ChooseSpec,
    pub duration: PhaseOutDuration,
    /// Printed source wording for source-linked durations (for example,
    /// "this enchantment"). Runtime identity still comes from the effect source.
    pub source_surface: Option<crate::SourceReferenceSurface>,
}

impl PhaseOutEffect {
    pub fn with_spec(target: ChooseSpec) -> Self {
        Self {
            target,
            duration: PhaseOutDuration::UntilNextUntap,
            source_surface: None,
        }
    }

    pub fn until_source_leaves(mut self) -> Self {
        self.duration = PhaseOutDuration::UntilSourceLeaves;
        self
    }

    pub fn with_source_surface(mut self, surface: crate::SourceReferenceSurface) -> Self {
        self.source_surface = Some(surface);
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct PhaseInEffect {
    pub target: ChooseSpec,
    /// An explicitly simultaneous phase-out set, selected before either set changes.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub simultaneous_phase_out: Option<ObjectFilter>,
}

impl PhaseInEffect {
    pub fn with_spec(target: ChooseSpec) -> Self {
        Self { target, simultaneous_phase_out: None }
    }
    pub fn exchange(phase_in: ObjectFilter, phase_out: ObjectFilter) -> Self {
        Self { target: ChooseSpec::all(phase_in), simultaneous_phase_out: Some(phase_out) }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct BecomeBlockedEffect { pub target: ChooseSpec }
impl BecomeBlockedEffect { pub fn with_spec(target: ChooseSpec)->Self { Self{target} } }

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct RemoveFromCombatEffect {
    pub target: ChooseSpec,
}

impl RemoveFromCombatEffect {
    pub fn with_spec(target: ChooseSpec) -> Self {
        Self { target }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct DrawForEachTaggedMatchingEffect {
    pub tag: crate::tag::TagKey,
    pub filter: ObjectFilter,
    pub player: PlayerFilter,
}

impl DrawForEachTaggedMatchingEffect {
    /// Compatibility payloads lower to the ordinary draw operation.
    pub fn draw_effect(&self) -> DrawCardsEffect {
        DrawCardsEffect::new(Value::TaggedSnapshotCount {
            tag: self.tag.clone(), filter: self.filter.clone(),
        }, self.player.clone())
    }

    pub fn new(player: PlayerFilter, tag: crate::tag::TagKey, filter: ObjectFilter) -> Self {
        Self {
            tag,
            filter,
            player,
        }
    }
}

/// Oracle-facing actor placement for an exile-top-library instruction.
///
/// The library owner remains semantic in `player`; this only distinguishes
/// “Target opponent exiles … from their library” from the imperative
/// “Exile … from target opponent's library” surface.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum ExileTopLibrarySurface {
    LibraryOwnerAsActor,
    /// "that player exiles that card face up instead" (Uba Mask): the top
    /// card of a replaced draw, named as the card that would be drawn. The
    /// library owner is the actor, exactly as `LibraryOwnerAsActor`.
    DrawnCardFaceUp,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ExileTopOfLibraryEffect {
    pub count: Value,
    pub player: PlayerFilter,
    pub surface: Option<ExileTopLibrarySurface>,
    pub moved_tags: Vec<crate::tag::TagKey>,
    pub accumulated_tags: Vec<crate::tag::TagKey>,
    /// Whether the cards are exiled face down without being revealed.
    pub face_down: bool,
}

impl ExileTopOfLibraryEffect {
    pub fn new(count: Value, player: PlayerFilter) -> Self {
        Self {
            count,
            player,
            surface: None,
            moved_tags: Vec::new(),
            accumulated_tags: Vec::new(),
            face_down: false,
        }
    }

    pub fn tag_moved(mut self, tag: impl Into<crate::tag::TagKey>) -> Self {
        self.moved_tags.push(tag.into());
        self
    }

    pub fn with_surface(mut self, surface: ExileTopLibrarySurface) -> Self {
        self.surface = Some(surface);
        self
    }

    pub fn append_tagged(mut self, tag: impl Into<crate::tag::TagKey>) -> Self {
        self.accumulated_tags.push(tag.into());
        self
    }

    pub fn face_down(mut self) -> Self {
        self.face_down = true;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct PreventDamageEffect<E> {
    pub amount: Value,
    pub target: ChooseSpec,
    pub until: Until,
    /// Retained damage-kind/source restrictions on this finite shield.
    #[cfg_attr(feature = "serde", serde(default))]
    pub damage_filter: DamageFilter,
    pub follow_up_effects: Vec<E>,
    pub source_of_your_choice: bool,
    pub protect_you_and_permanents_you_control: bool,
    /// One finite prevention budget shared by every damage recipient.
    #[cfg_attr(feature = "serde", serde(default))]
    pub protect_all: bool,
    /// "Prevent the next N damage ... to any number of targets, divided as
    /// you choose": the amount is divided among the targets as the spell is
    /// cast (CR 601.2d) and each target gets its own shield of its share
    /// (CR 615.7).
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "serialized_bool_is_false"))]
    pub divided: bool,
}

impl<E> PreventDamageEffect<E> {
    pub fn new(amount: Value, target: ChooseSpec, until: Until) -> Self {
        Self {
            amount,
            target,
            until,
            damage_filter: DamageFilter::all(),
            follow_up_effects: Vec::new(),
            source_of_your_choice: false,
            protect_you_and_permanents_you_control: false,
            protect_all: false,
            divided: false,
        }
    }

    pub fn with_follow_up_effects(mut self, effects: Vec<E>) -> Self {
        self.follow_up_effects = effects;
        self
    }

    pub fn with_source_of_your_choice(mut self) -> Self {
        self.source_of_your_choice = true;
        self
    }

    pub fn with_filter(mut self, filter: DamageFilter) -> Self {
        self.damage_filter = filter;
        self
    }

    pub fn protecting_you_and_permanents_you_control(mut self) -> Self {
        self.protect_you_and_permanents_you_control = true;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct PreventAllDamageToTargetEffect<E> {
    pub target: ChooseSpec,
    pub until: Until,
    pub follow_up_effects: Vec<E>,
    /// Only combat damage is prevented (Inkshield).
    #[cfg_attr(feature = "serde", serde(default))]
    pub combat_only: bool,
    #[cfg_attr(feature = "serde", serde(default))]
    pub damage_filter: DamageFilter,
    /// Choose a color as this effect resolves, without changing the source's
    /// stored choice or declaring another target.
    #[cfg_attr(feature = "serde", serde(default))]
    pub source_color_of_your_choice: bool,
    /// "by a source of your choice" (Shieldmage Advocate): the controller
    /// chooses one source as the effect resolves.
    #[cfg_attr(feature = "serde", serde(default))]
    pub source_of_your_choice: bool,
}

impl<E> PreventAllDamageToTargetEffect<E> {
    pub fn new(target: ChooseSpec, until: Until) -> Self {
        Self {
            target,
            until,
            follow_up_effects: Vec::new(),
            combat_only: false,
            damage_filter: DamageFilter::all(),
            source_color_of_your_choice: false,
            source_of_your_choice: false,
        }
    }

    pub fn combat_only(mut self) -> Self {
        self.combat_only = true;
        self
    }

    pub fn with_filter(mut self, filter: DamageFilter) -> Self {
        self.damage_filter = filter;
        self
    }

    pub fn with_source_color_choice(mut self) -> Self {
        self.source_color_of_your_choice = true;
        self
    }

    pub fn with_source_of_your_choice(mut self) -> Self {
        self.source_of_your_choice = true;
        self
    }

    pub fn with_follow_up_effects(mut self, effects: Vec<E>) -> Self {
        self.follow_up_effects = effects;
        self
    }
}

/// How much of the next matching damage event a one-shot prevention shield
/// prevents (CR 615.1): all of it, half of it rounded down ("prevent half
/// that damage, rounded down", Dark Sphere), or all but a fixed amount
/// ("prevent all but 1 of that damage", Forcefield), or exactly an amount
/// ("Prevent X of that damage, where X is the amount of mana that player
/// paid this way", Errant Minion), resolved when the shield is created.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Default, TagKeyWalk)]
pub enum NextTimeDamagePreventionPortion {
    #[default]
    All,
    HalfRoundedDown,
    AllBut(u32),
    Exactly(Value),
    /// "instead that source deals that much damage to you and this spell
    /// deals that much damage to that source's controller" (Eye for an Eye):
    /// nothing is prevented; the damage is dealt and the reflection rider
    /// also happens. Appended for wire stability.
    ReflectOnly,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct PreventNextTimeDamageEffect<E = ()> {
    pub source: PreventNextTimeDamageSource,
    pub target: PreventNextTimeDamageTarget,
    pub reflect_damage_to_source_controller: bool,
    /// The reflection happens only when the prevented damage's source
    /// matches this filter as the damage is prevented ("If damage from a red
    /// source is prevented this way, ...").
    #[cfg_attr(feature = "serde", serde(default))]
    pub reflect_source_filter: Option<ObjectFilter>,
    pub follow_up_effects: Vec<E>,
    /// The part of the next damage event the shield prevents.
    #[cfg_attr(feature = "serde", serde(default))]
    pub portion: NextTimeDamagePreventionPortion,
    /// "would deal combat damage": only a combat damage event uses the shield.
    #[cfg_attr(feature = "serde", serde(default))]
    pub combat_only: bool,
    /// An unused shield expires when the current combat phase ends (CR 615.3).
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "serialized_bool_is_false"))]
    pub this_combat: bool,
}

impl<E> PreventNextTimeDamageEffect<E> {
    pub fn new(source: PreventNextTimeDamageSource, target: PreventNextTimeDamageTarget) -> Self {
        Self {
            source,
            target,
            reflect_damage_to_source_controller: false,
            reflect_source_filter: None,
            follow_up_effects: Vec::new(),
            portion: NextTimeDamagePreventionPortion::All,
            combat_only: false,
            this_combat: false,
        }
    }

    pub fn with_follow_up_effects(mut self, effects: Vec<E>) -> Self {
        self.follow_up_effects = effects;
        self
    }

    pub fn with_portion(mut self, portion: NextTimeDamagePreventionPortion) -> Self {
        self.portion = portion;
        self
    }

    pub fn combat_damage_only(mut self) -> Self {
        self.combat_only = true;
        self
    }

    pub fn reflecting_to_source_controller(mut self) -> Self {
        self.reflect_damage_to_source_controller = true;
        self
    }

    pub fn reflecting_only_from_source_matching(mut self, filter: ObjectFilter) -> Self {
        self.reflect_source_filter = Some(filter);
        self
    }
}

/// Register a one-shot replacement that performs typed effects instead of the
/// next damage event to the chosen target this turn.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ReplaceNextDamageToTargetEffect<E> {
    pub target: ChooseSpec,
    pub replacement_effects: Vec<E>,
}

impl<E> ReplaceNextDamageToTargetEffect<E> {
    pub fn new(target: ChooseSpec, replacement_effects: Vec<E>) -> Self {
        Self {
            target,
            replacement_effects,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub enum RedirectNextDamageDestination {
    Controller,
    TargetObject,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct RedirectNextDamageToTargetEffect {
    pub amount: Option<Value>,
    pub protected_target: Option<ChooseSpec>,
    pub destination: RedirectNextDamageDestination,
    pub destination_target: Option<ChooseSpec>,
    /// "The next N damage that a source of your choice would deal ...": the
    /// source is chosen as the effect resolves and only its damage is
    /// redirected (CR 609.7a, 614.9).
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "serialized_bool_is_false"))]
    pub source_of_your_choice: bool,
    /// "... to you and/or permanents you control": the redirected damage is
    /// damage to the controller or to a permanent matching this filter.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub protect_you_and_permanents: Option<ObjectFilter>,
}

impl RedirectNextDamageToTargetEffect {
    pub fn new(amount: impl Into<Value>, target: ChooseSpec) -> Self {
        Self {
            amount: Some(amount.into()),
            protected_target: None,
            destination: RedirectNextDamageDestination::TargetObject,
            destination_target: Some(target),
            source_of_your_choice: false,
            protect_you_and_permanents: None,
        }
    }

    pub fn to_controller(amount: impl Into<Value>, protected_target: ChooseSpec) -> Self {
        Self {
            amount: Some(amount.into()),
            protected_target: Some(protected_target),
            destination: RedirectNextDamageDestination::Controller,
            destination_target: None,
            source_of_your_choice: false,
            protect_you_and_permanents: None,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct RedirectNextTimeDamageToSourceEffect {
    pub source: RedirectNextTimeDamageSource,
    /// Earlier admitted payloads represent unqualified damage.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "serialized_bool_is_false"))]
    pub combat_only: bool,
    pub target: Option<ChooseSpec>,
    pub destination: RedirectNextTimeDamageDestination,
    pub destination_target: Option<ChooseSpec>,
    pub all_this_turn: bool,
}

impl RedirectNextTimeDamageToSourceEffect {
    pub fn new(source: RedirectNextTimeDamageSource, target: ChooseSpec) -> Self {
        Self {
            source,
            combat_only: false,
            target: Some(target),
            destination: RedirectNextTimeDamageDestination::SourceObject,
            destination_target: None,
            all_this_turn: false,
        }
    }

    pub fn from_source_target(source: ChooseSpec) -> Self {
        Self {
            source: RedirectNextTimeDamageSource::Target(source),
            combat_only: false,
            target: None,
            destination: RedirectNextTimeDamageDestination::SourceController,
            destination_target: None,
            all_this_turn: false,
        }
    }

    pub fn to_controller(mut self) -> Self {
        self.destination = RedirectNextTimeDamageDestination::Controller;
        self.destination_target = None;
        self
    }

    pub fn to_damage_source(mut self) -> Self {
        self.destination = RedirectNextTimeDamageDestination::DamageSource;
        self.destination_target = None;
        self
    }

    pub fn to_source_controller(mut self) -> Self {
        self.destination = RedirectNextTimeDamageDestination::SourceController;
        self.destination_target = None;
        self
    }

    pub fn to_target(mut self, target: ChooseSpec) -> Self {
        self.destination = RedirectNextTimeDamageDestination::TargetObject;
        self.destination_target = Some(target);
        self
    }

    pub fn all_this_turn(mut self) -> Self {
        self.all_this_turn = true;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum TimedDamageRedirectDestination { Target, Source, Controller, DamageSourceController }

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct TimedDamageRedirectionScope {
    pub source_filter: ObjectFilter,
    pub source_target: Option<ChooseSpec>,
    pub protected_target: Option<ChooseSpec>,
    pub player_filter: Option<PlayerFilter>,
    pub object_filter: Option<ObjectFilter>,
    pub combat_only: bool,
    pub destination: TimedDamageRedirectDestination,
    pub mode: crate::ReplacementApplyMode,
    #[cfg_attr(feature = "serde", serde(default))]
    pub optional_by_controller: bool,
    pub display: String,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct RedirectAllDamageThisTurnToTargetEffect {
    pub player_filter: PlayerFilter,
    pub object_filter: ObjectFilter,
    pub target: ChooseSpec,
    #[cfg_attr(feature = "serde", serde(default))]
    pub scope: Option<TimedDamageRedirectionScope>,
}

impl RedirectAllDamageThisTurnToTargetEffect {
    pub fn new(
        player_filter: PlayerFilter,
        object_filter: ObjectFilter,
        target: ChooseSpec,
    ) -> Self {
        Self {
            player_filter,
            object_filter,
            target,
            scope: None,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
#[cfg_attr(feature = "serde", serde(bound(deserialize = "C: serde::Deserialize<'de>")))]
pub struct GrantPlayTaggedEffect<C> {
    pub tag: crate::tag::TagKey,
    pub player: PlayerFilter,
    pub duration: GrantPlayTaggedDuration,
    /// Authored duration placement and tagged-card reference wording.
    /// Gameplay semantics remain in the ordinary typed grant fields.
    pub surface: Option<crate::GrantPlayTaggedSurface>,
    pub allow_land: bool,
    /// Semantic mana conversion used while casting the granted cards.
    pub mana_spend_mode: crate::value_model::ManaSpendMode,
    /// New exact-selection route. Legacy artifacts omit false and retain
    /// their earlier independently tracked spending permission.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "legacy_tagged_play_mana"))]
    pub permission_bound_mana: bool,
    /// Bind only the tagged object incarnation, never a successor with the same stable identity.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "serialized_bool_is_false"))]
    pub exact_tagged_objects: bool,
    /// Compatibility flag for older render-pattern predicates. This is true
    /// for both flexible modes; new code must inspect `mana_spend_mode` when
    /// the distinction between color and type matters.
    pub allow_any_color_for_cast: bool,
    pub while_on_top_of_library: bool,
    pub filter: Option<ObjectFilter>,
    /// Restriction on the proposed spell, checked when casting a face.
    #[cfg_attr(feature = "serde", serde(default))]
    pub spell_filter: Option<ObjectFilter>,
    pub during_turns_counter_put_on_source: Option<CounterType>,
    /// Additional mana cost imposed on nonland cards cast through this exact
    /// tagged play permission.
    pub spell_cost_increase: Option<ManaCost>,
    /// "If that spell doesn't target <filter>, it costs {N} more to cast this
    /// way": `spell_cost_increase` applies only when none of the spell's
    /// chosen targets (CR 601.2c, before cost determination in 601.2f) is an
    /// object matching this filter. Appended; absent in older artifacts.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub spell_cost_increase_unless_targets: Option<ObjectFilter>,
    /// Mana reduction for spells cast through this exact permission.
    #[cfg_attr(feature = "serde", serde(default))]
    pub spell_cost_reduction: Option<ManaCost>,
    /// Whether a land played through this exact tagged permission enters
    /// tapped.
    pub lands_enter_tapped: bool,
    /// True when the granted pool holds more than one card, selecting plural
    /// "cast spells from among those exiled cards" wording over the singular
    /// "cast that card this turn". Purely cosmetic; resolution is unaffected.
    pub cast_pool_is_plural: bool,
    /// Total number of plays shared by the tagged collection. `None` grants
    /// each tagged card independently; `Some(1)` models "play one of those
    /// cards" while deferring the choice until a card is actually played.
    pub max_plays: Option<u32>,
    /// Required replacement price for a spell cast through this permission.
    /// This does not create a separate optional price or change a land play.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub alternative_cost: Option<crate::TotalCost<C>>,
    /// "During any turn you attacked with <filter>, you may play that card":
    /// the persistent grant is active only during turns in which its player
    /// attacked with enough matching creatures. Appended; absent in older
    /// artifacts.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub during_turns_attacked_with: Option<AttackedWithTurnCondition>,
    /// "You may cast this card from exile as long as you've cast another
    /// spell this turn": the persistent grant is active only while its
    /// player has already cast at least one spell this turn (any spell
    /// counted before this cast is "another"). Appended; absent in older
    /// artifacts.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "serialized_bool_is_false"))]
    pub during_turns_cast_another_spell: bool,
    /// "That spell has undaunted." (Durnan of the Yawning Portal): a spell
    /// cast through this permission costs this much generic mana less for
    /// each opponent its caster has, counted as the cost is determined
    /// (CR 702.125a, 601.2f). Appended; absent in older artifacts.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "serialized_u32_is_zero"))]
    pub spell_cost_reduction_per_opponent: u32,
    /// "you may cast the exiled card during your turn": the permission is
    /// usable only while its player is the active player. Appended; absent
    /// in older artifacts.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "serialized_bool_is_false"))]
    pub during_your_turns: bool,
    /// "by waterbending {X} rather than paying its mana cost, where X is its
    /// mana value" (Hama, the Bloodbender): each X in `alternative_cost` is
    /// bound to the granted card's mana value when the permission is created.
    /// Appended; absent in older artifacts.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "serialized_bool_is_false"))]
    pub alternative_cost_x_is_mana_value: bool,
    /// "For as long as they remain exiled, you may play them if you control
    /// a Wizard" (Flameshape, Possibility Technician): the lasting permission
    /// is usable only while its player controls a permanent matching this
    /// filter (read as the card is played, not when the permission is
    /// created). Appended; absent in older artifacts.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub while_player_controls: Option<ObjectFilter>,
    /// A resolving effect duration: ends permanently when its player no longer controls a match.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub control_duration: Option<ObjectFilter>,
    /// "If you do, it enters tapped." (Kaldring, the Rimestaff): a land
    /// played or a permanent spell cast through this permission enters the
    /// battlefield tapped. Appended; absent in older artifacts.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "serialized_bool_is_false"))]
    pub permanents_enter_tapped: bool,
    /// "For each card exiled this way, the player who exiled it may play it"
    /// (Vulcan Mind-Meld): each tagged card's permission belongs to the
    /// player recorded as having exiled it, not to `player`. Appended;
    /// absent in older artifacts.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "serialized_bool_is_false"))]
    pub beneficiary_is_each_exiler: bool,
}

#[cfg(feature = "serde")]
fn serialized_u32_is_zero(value: &u32) -> bool { *value == 0 }

/// Turns in which the permission's player attacked with at least `minimum`
/// distinct creatures matching `filter` (CR 508.1: a creature "attacked"
/// once it was declared as an attacker that turn).
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct AttackedWithTurnCondition {
    pub filter: ObjectFilter,
    pub minimum: u32,
}

#[cfg(feature = "serde")]
fn legacy_tagged_play_mana(bound: &bool) -> bool { !*bound }

impl<C> GrantPlayTaggedEffect<C> {
    pub fn new(
        tag: crate::tag::TagKey,
        player: PlayerFilter,
        duration: GrantPlayTaggedDuration,
        allow_land: bool,
        mana_spend_mode: impl Into<crate::value_model::ManaSpendMode>,
    ) -> Self {
        let mana_spend_mode = mana_spend_mode.into();
        Self {
            tag,
            player,
            duration,
            surface: None,
            allow_land,
            mana_spend_mode,
            permission_bound_mana: false,
            exact_tagged_objects: false,
            allow_any_color_for_cast: mana_spend_mode.allows_any_color(),
            while_on_top_of_library: false,
            filter: None,
            spell_filter: None,
            during_turns_counter_put_on_source: None,
            spell_cost_increase: None,
            spell_cost_increase_unless_targets: None,
            spell_cost_reduction: None,
            lands_enter_tapped: false,
            cast_pool_is_plural: false,
            max_plays: None,
            alternative_cost: None,
            during_turns_attacked_with: None,
            during_turns_cast_another_spell: false,
            spell_cost_reduction_per_opponent: 0,
            during_your_turns: false,
            alternative_cost_x_is_mana_value: false,
            while_player_controls: None,
            control_duration: None,
            permanents_enter_tapped: false,
            beneficiary_is_each_exiler: false,
        }
    }

    /// Give each tagged card's permission to the player who exiled it.
    pub fn to_each_exiler(mut self) -> Self {
        self.beneficiary_is_each_exiler = true;
        self
    }

    pub fn with_spell_cost_reduction_per_opponent(mut self, amount: u32) -> Self {
        self.spell_cost_reduction_per_opponent = amount;
        self
    }

    pub fn during_turns_attacked_with(mut self, condition: AttackedWithTurnCondition) -> Self {
        self.during_turns_attacked_with = Some(condition);
        self
    }

    pub fn during_turns_cast_another_spell(mut self) -> Self {
        self.during_turns_cast_another_spell = true;
        self
    }

    pub fn with_alternative_cost(mut self, cost: crate::TotalCost<C>) -> Self {
        self.alternative_cost = Some(cost);
        self
    }

    pub fn cast_pool_is_plural(mut self, plural: bool) -> Self {
        self.cast_pool_is_plural = plural;
        self
    }

    pub fn with_max_plays(mut self, max_plays: Option<u32>) -> Self {
        self.max_plays = max_plays;
        self
    }

    pub fn with_surface(mut self, surface: crate::GrantPlayTaggedSurface) -> Self {
        self.surface = Some(surface);
        self
    }

    pub fn with_mana_spend_mode(mut self, mode: crate::value_model::ManaSpendMode) -> Self {
        self.mana_spend_mode = mode;
        self.allow_any_color_for_cast = mode.allows_any_color();
        self
    }

    pub fn while_on_top_of_library(mut self) -> Self {
        self.while_on_top_of_library = true;
        self
    }

    pub fn with_filter(mut self, filter: ObjectFilter) -> Self {
        self.filter = Some(filter);
        self
    }

    pub fn during_turns_counter_put_on_source(mut self, counter_type: CounterType) -> Self {
        self.during_turns_counter_put_on_source = Some(counter_type);
        self
    }

    pub fn with_spell_cost_reduction(mut self, cost: ManaCost) -> Self {
        self.spell_cost_reduction = Some(cost);
        self
    }

    pub fn with_spell_cost_increase(mut self, cost: ManaCost) -> Self {
        self.spell_cost_increase = Some(cost);
        self
    }

    /// Condition the permission's `spell_cost_increase` on the cast spell not
    /// targeting an object matching `filter`.
    pub fn with_spell_cost_increase_unless_targets(mut self, filter: ObjectFilter) -> Self {
        self.spell_cost_increase_unless_targets = Some(filter);
        self
    }

    pub fn with_lands_enter_tapped(mut self, enabled: bool) -> Self {
        self.lands_enter_tapped = enabled;
        self
    }
}

/// Where a zone-change replacement puts an object when the replacement
/// destination is its owner's library.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum ZoneReplacementLibraryPlacement {
    Top,
    Bottom,
    TopOrBottom,
}

/// A follow-up that is created only when a concrete zone replacement actually
/// exiles its watched object.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum LinkedExileFollowUp {
    /// Return that exact exiled object to its owner's hand at the beginning of
    /// the next end step.
    ReturnToHandAtNextEndStep,
    /// That exact exiled card becomes plotted (CR 702.170c), e.g. Lilah,
    /// Undefeated Slickshot.
    BecomePlotted,
    /// If that exact exiled card doesn't have suspend, it gains suspend
    /// (CR 702.62a), e.g. Gandalf of the Secret Fire.
    GainSuspendIfMissing,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct RegisterZoneReplacementEffect {
    pub target: ChooseSpec,
    pub from_zone: Option<crate::zone::Zone>,
    pub to_zone: Option<crate::zone::Zone>,
    pub replacement_zone: crate::zone::Zone,
    pub library_placement: Option<ZoneReplacementLibraryPlacement>,
    pub mode: ReplacementApplyMode,
    pub optional: bool,
    pub choice_description: Option<String>,
    pub counters: Vec<(CounterType, u32)>,
    pub linked_exile_follow_up: Option<LinkedExileFollowUp>,
}

impl RegisterZoneReplacementEffect {
    pub fn new(
        target: ChooseSpec,
        from_zone: Option<crate::zone::Zone>,
        to_zone: Option<crate::zone::Zone>,
        replacement_zone: crate::zone::Zone,
        mode: ReplacementApplyMode,
    ) -> Self {
        Self {
            target,
            from_zone,
            to_zone,
            replacement_zone,
            library_placement: None,
            mode,
            optional: false,
            choice_description: None,
            counters: Vec::new(),
            linked_exile_follow_up: None,
        }
    }

    pub fn optional(mut self, description: impl Into<String>) -> Self {
        self.optional = true;
        self.choice_description = Some(description.into());
        self
    }

    pub fn with_counters(mut self, counters: Vec<(CounterType, u32)>) -> Self {
        self.counters = counters;
        self
    }

    pub fn with_library_placement(mut self, placement: ZoneReplacementLibraryPlacement) -> Self {
        self.library_placement = Some(placement);
        self
    }

    pub fn with_linked_exile_follow_up(mut self, follow_up: LinkedExileFollowUp) -> Self {
        self.linked_exile_follow_up = Some(follow_up);
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct RegisterFutureZoneReplacementEffect {
    pub filter: crate::filter_model::ObjectFilter,
    pub from_zone: Option<crate::zone::Zone>,
    pub to_zone: Option<crate::zone::Zone>,
    pub replacement_zone: crate::zone::Zone,
    pub mode: ReplacementApplyMode,
    pub cause_filter: Option<crate::cause_model::CauseFilter>,
    pub require_cause_source_match: bool,
    pub link_exiled_to_source: bool,
    /// Authored as "If an instant or sorcery spell cast this way would be put
    /// into your graveyard, exile it instead" rather than "If that spell ...".
    #[cfg_attr(feature = "serde", serde(default))]
    pub cast_this_way_surface: bool,
    /// The authored rider says the spell was cast from your graveyard this way.
    #[cfg_attr(feature = "serde", serde(default))]
    pub cast_from_your_graveyard_surface: bool,
    /// The authored rider refers to a collection as "those spells".
    #[cfg_attr(feature = "serde", serde(default))]
    pub those_spells_surface: bool,
}

/// Register an event-local program over a future event, independently of
/// the registering spell or ability remaining on the battlefield.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct RegisterEventReplacementEffect<E = ()> {
    /// When present, bind one exact object at registration rather than
    /// permitting a later incarnation of a tagged physical card to match.
    #[cfg_attr(feature = "serde", serde(default))]
    pub target: Option<ChooseSpec>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub resolving_object_only: bool,
    pub event: crate::ReplacedEventSpec,
    pub replacement_effects: Vec<E>,
    pub mode: ReplacementApplyMode,
    pub display: String,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct RegisterDrawReplacementEffect<E = ()> {
    pub player: PlayerFilter,
    pub replacement_effects: Vec<E>,
    pub mode: ReplacementApplyMode,
    #[cfg_attr(feature = "serde", serde(default))]
    pub player_target: Option<ChooseSpec>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub display: Option<String>,
    /// Replace the player's next game loss instead of a draw ("The next time
    /// you would lose the game this turn, instead ...", Stunning Reversal).
    /// Appended with a serde default for wire stability.
    #[cfg_attr(feature = "serde", serde(default))]
    pub lose_game: bool,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct RegisterManaReplacementEffect {
    pub source_filter: crate::filter_model::ObjectFilter,
    pub replacement_mana: Vec<ManaSymbol>,
    pub mode: ReplacementApplyMode,
}

/// Register one typed mana-production rewrite. A target is announced with the
/// activating/casting instruction and is locked to that exact incarnation.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct RegisterManaRewriteEffect {
    pub rule: crate::mana::ManaOutputRewrite,
    #[cfg_attr(feature = "serde", serde(deserialize_with = "crate::mana::deserialize_required_mana_option"))]
    pub target: Option<ChooseSpec>,
    pub mode: ReplacementApplyMode,
    pub display: String,
}

/// "Until end of turn, if you would put one or more +1/+1 counters on a
/// creature you control, put that many plus one +1/+1 counters on it
/// instead": a resolved replacement effect (CR 611.2a, 614.1a) that adds
/// `additional` counters to each matching placement for its duration,
/// independent of the source remaining on the battlefield.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct RegisterCounterPlacementReplacementEffect {
    pub filter: crate::filter_model::ObjectFilter,
    /// None covers placements by any player; legacy effects apply only to you.
    #[cfg_attr(feature = "serde", serde(default = "counter_placement_default_actor"))]
    pub actor: Option<crate::filter_model::PlayerFilter>,
    pub counter_type: Option<CounterType>,
    pub additional: u32,
    pub mode: ReplacementApplyMode,
}

impl RegisterCounterPlacementReplacementEffect {
    pub fn new(
        filter: crate::filter_model::ObjectFilter,
        counter_type: Option<CounterType>,
        additional: u32,
        mode: ReplacementApplyMode,
    ) -> Self {
        Self {
            filter,
            actor: counter_placement_default_actor(),
            counter_type,
            additional,
            mode,
        }
    }
}

fn counter_placement_default_actor() -> Option<crate::filter_model::PlayerFilter> {
    Some(crate::filter_model::PlayerFilter::You)
}

/// "Until end of turn, if one or more tokens would be created under your
/// control, twice that many of those tokens are created instead." (Kaya,
/// Geist Hunter): a resolved replacement effect (CR 611.2a, 614.1a) that
/// multiplies each matching token creation by `factor` for its duration,
/// independent of the source remaining on the battlefield.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct RegisterTokenCreationMultiplierEffect {
    /// Whose token creations are multiplied, relative to the effect's
    /// controller ("under your control").
    pub controller: crate::filter_model::PlayerFilter,
    pub factor: u32,
    pub mode: ReplacementApplyMode,
}

impl RegisterTokenCreationMultiplierEffect {
    pub fn new(
        controller: crate::filter_model::PlayerFilter,
        factor: u32,
        mode: ReplacementApplyMode,
    ) -> Self {
        Self {
            controller,
            factor,
            mode,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct RegisterDamagedBySourceZoneReplacementEffect {
    pub filter: crate::filter_model::ObjectFilter,
    pub from_zone: Option<crate::zone::Zone>,
    pub to_zone: Option<crate::zone::Zone>,
    pub replacement_zone: crate::zone::Zone,
    pub mode: ReplacementApplyMode,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct RegisterEnterUnderControlReplacementEffect {
    pub filter: crate::filter_model::ObjectFilter,
    pub mode: ReplacementApplyMode,
}

/// Registers a temporary replacement that makes matching permanents enter tapped.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct RegisterEnterTappedReplacementEffect {
    pub filter: crate::filter_model::ObjectFilter,
    pub mode: ReplacementApplyMode,
}

/// Registers an entry-counter replacement over future matching entrants.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct RegisterEnterWithCountersReplacementEffect {
    /// Objects selected now whose next entry is modified; their current object
    /// identities are frozen so a later zone incarnation does not qualify.
    pub objects: Option<ChooseSpec>,
    /// Known type of the referenced object when this instruction was created.
    /// This names the object without requiring it to retain that type at entry.
    pub object_reference_type: Option<crate::types::CardType>,
    pub filter: crate::filter_model::ObjectFilter,
    pub counter_type: CounterType,
    pub count: Value,
    pub mode: ReplacementApplyMode,
}

impl RegisterEnterWithCountersReplacementEffect {
    pub fn new(
        filter: crate::filter_model::ObjectFilter,
        counter_type: CounterType,
        count: Value,
        mode: ReplacementApplyMode,
    ) -> Self {
        Self {
            objects: None,
            object_reference_type: None,
            filter,
            counter_type,
            count,
            mode,
        }
    }
    pub fn with_objects(mut self, objects: ChooseSpec) -> Self {
        self.objects = Some(objects);
        self
    }
}

/// Registers a turn-scoped replacement for the next simultaneous batch in
/// which one or more matching permanents would enter. Every matching member
/// of that batch enters with the additional counters, then the replacement is
/// consumed. If no matching batch occurs, it expires during cleanup.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct RegisterNextBatchEnterWithCountersEffect {
    pub filter: crate::filter_model::ObjectFilter,
    pub counter_type: CounterType,
    pub count: Value,
    /// When present, the replacement matches only the future zone object
    /// whose stable identity was captured under this resolution tag.
    pub same_stable_id_tag: Option<crate::tag::TagKey>,
}

impl RegisterNextBatchEnterWithCountersEffect {
    pub fn new(
        filter: crate::filter_model::ObjectFilter,
        counter_type: CounterType,
        count: Value,
    ) -> Self {
        Self {
            filter,
            counter_type,
            count,
            same_stable_id_tag: None,
        }
    }

    pub fn same_stable_id_as_tag(mut self, tag: impl Into<crate::tag::TagKey>) -> Self {
        self.same_stable_id_tag = Some(tag.into());
        self
    }
}

/// "The next time one or more creatures or planeswalkers enter this turn,
/// they enter as copies of the chosen creature" (Mystic Reflection):
/// registers a turn-scoped replacement for the next simultaneous batch in
/// which one or more matching permanents would enter. Every matching member
/// of that batch enters as a copy of the object `copy_source` names at
/// registration (CR 614.1c, 707.2), then the replacement is consumed.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct RegisterNextBatchEnterAsCopyEffect {
    pub filter: crate::filter_model::ObjectFilter,
    pub copy_source: ChooseSpec,
}

impl RegisterNextBatchEnterAsCopyEffect {
    pub fn new(filter: crate::filter_model::ObjectFilter, copy_source: ChooseSpec) -> Self {
        Self {
            filter,
            copy_source,
        }
    }
}

impl RegisterEnterTappedReplacementEffect {
    pub fn new(filter: crate::filter_model::ObjectFilter, mode: ReplacementApplyMode) -> Self {
        Self { filter, mode }
    }
}

impl RegisterEnterUnderControlReplacementEffect {
    pub fn new(filter: crate::filter_model::ObjectFilter, mode: ReplacementApplyMode) -> Self {
        Self { filter, mode }
    }
}

impl RegisterFutureZoneReplacementEffect {
    pub fn new(
        filter: crate::filter_model::ObjectFilter,
        from_zone: Option<crate::zone::Zone>,
        to_zone: Option<crate::zone::Zone>,
        replacement_zone: crate::zone::Zone,
        mode: ReplacementApplyMode,
    ) -> Self {
        Self {
            filter,
            from_zone,
            to_zone,
            replacement_zone,
            mode,
            cause_filter: None,
            require_cause_source_match: false,
            link_exiled_to_source: false,
            cast_this_way_surface: false,
            cast_from_your_graveyard_surface: false,
            those_spells_surface: false,
        }
    }

    pub fn with_cast_this_way_surface(mut self) -> Self {
        self.cast_this_way_surface = true;
        self
    }

    pub fn with_cast_from_your_graveyard_surface(mut self) -> Self {
        self.cast_from_your_graveyard_surface = true;
        self
    }

    pub fn with_those_spells_surface(mut self) -> Self {
        self.those_spells_surface = true;
        self
    }

    pub fn with_cause_filter(mut self, cause_filter: crate::cause_model::CauseFilter) -> Self {
        self.cause_filter = Some(cause_filter);
        self
    }

    pub fn requiring_cause_source_match(mut self) -> Self {
        self.require_cause_source_match = true;
        self
    }

    pub fn linking_exiled_to_source(mut self) -> Self {
        self.link_exiled_to_source = true;
        self
    }
}

impl<E> RegisterDrawReplacementEffect<E> {
    pub fn new(
        player: PlayerFilter,
        replacement_effects: Vec<E>,
        mode: ReplacementApplyMode,
    ) -> Self {
        Self {
            player,
            replacement_effects,
            mode,
            player_target: None,
            display: None,
            lose_game: false,
        }
    }
}

impl RegisterManaReplacementEffect {
    pub fn new(
        source_filter: crate::filter_model::ObjectFilter,
        replacement_mana: Vec<ManaSymbol>,
        mode: ReplacementApplyMode,
    ) -> Self {
        Self {
            source_filter,
            replacement_mana,
            mode,
        }
    }
}

impl RegisterDamagedBySourceZoneReplacementEffect {
    pub fn new(
        filter: crate::filter_model::ObjectFilter,
        from_zone: Option<crate::zone::Zone>,
        to_zone: Option<crate::zone::Zone>,
        replacement_zone: crate::zone::Zone,
        mode: ReplacementApplyMode,
    ) -> Self {
        Self {
            filter,
            from_zone,
            to_zone,
            replacement_zone,
            mode,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(from = "LearnWire"))]
#[derive(Debug, Clone, PartialEq, Default, TagKeyWalk, Hash)]
pub struct LearnEffect {
    #[cfg_attr(feature = "serde", serde(default))]
    pub outside_card_filter: Option<ObjectFilter>,
}

#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum LearnWire {
    Legacy(()),
    Definition { #[serde(default)] outside_card_filter: Option<ObjectFilter> },
}
#[cfg(feature = "serde")]
impl From<LearnWire> for LearnEffect {
    fn from(value: LearnWire) -> Self {
        match value {
            LearnWire::Legacy(()) => Self::new(),
            LearnWire::Definition { outside_card_filter } => Self { outside_card_filter },
        }
    }
}

impl LearnEffect {
    pub fn new() -> Self { Self { outside_card_filter: None } }
    pub fn retrieve_outside_or_rummage(filter: ObjectFilter) -> Self { Self { outside_card_filter: Some(filter) } }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct InvestigateEffect {
    pub count: Value,
    pub player: PlayerFilter,
}

impl InvestigateEffect {
    pub fn new(count: Value, player: PlayerFilter) -> Self {
        Self { count, player }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct GainLifeEffect {
    pub amount: Value,
    pub player: ChooseSpec,
}

impl GainLifeEffect {
    pub fn new(amount: impl Into<Value>, player: ChooseSpec) -> Self {
        Self {
            amount: amount.into(),
            player,
        }
    }

    pub fn with_filter(amount: impl Into<Value>, player: PlayerFilter) -> Self {
        Self::new(amount, ChooseSpec::Player(player))
    }

    pub fn you(amount: impl Into<Value>) -> Self {
        Self::with_filter(amount, PlayerFilter::You)
    }

    pub fn target_player(amount: impl Into<Value>) -> Self {
        Self::new(amount, ChooseSpec::target_player())
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct IncreaseSpeedEffect {
    pub amount: Value,
    pub player: PlayerFilter,
}

impl IncreaseSpeedEffect {
    pub fn new(amount: impl Into<Value>, player: PlayerFilter) -> Self {
        Self {
            amount: amount.into(),
            player,
        }
    }

    pub fn you(amount: impl Into<Value>) -> Self {
        Self::new(amount, PlayerFilter::You)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ReduceSpeedEffect {
    pub amount: Value,
    pub player: PlayerFilter,
    pub minimum: u8,
}

impl ReduceSpeedEffect {
    pub fn new(amount: impl Into<Value>, player: PlayerFilter, minimum: u8) -> Self {
        Self {
            amount: amount.into(),
            player,
            minimum,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk, Hash)]
#[cfg_attr(feature = "serde", serde(from = "UnitOrDescriptiveEffectWire"))]
pub struct CipherEffect { pub descriptive: bool }

impl CipherEffect {
    pub fn new() -> Self { Self { descriptive: false } }
}
#[cfg(feature = "serde")]
impl From<UnitOrDescriptiveEffectWire> for CipherEffect {
    fn from(value: UnitOrDescriptiveEffectWire) -> Self {
        match value { UnitOrDescriptiveEffectWire::Legacy(()) => Self::new(), UnitOrDescriptiveEffectWire::Definition { descriptive } => Self { descriptive } }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk, Hash)]
#[cfg_attr(feature = "serde", serde(from = "UnitOrDescriptiveEffectWire"))]
pub struct UnearthEffect { pub descriptive: bool }

impl UnearthEffect {
    pub fn new() -> Self { Self { descriptive: false } }
    pub fn return_with_haste_and_exile_deadline() -> Self { Self { descriptive: true } }
}
#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum UnitOrDescriptiveEffectWire { Legacy(()), Definition { #[serde(default)] descriptive: bool } }
#[cfg(feature = "serde")]
impl From<UnitOrDescriptiveEffectWire> for UnearthEffect {
    fn from(value: UnitOrDescriptiveEffectWire) -> Self {
        match value { UnitOrDescriptiveEffectWire::Legacy(()) => Self::new(), UnitOrDescriptiveEffectWire::Definition { descriptive } => Self { descriptive } }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub struct NinjutsuCostEffect;

impl NinjutsuCostEffect {
    pub fn new() -> Self {
        Self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub struct SneakCostEffect;

impl SneakCostEffect {
    pub fn new() -> Self {
        Self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub struct ConspireCostEffect;

impl ConspireCostEffect {
    pub fn new() -> Self {
        Self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub struct NinjutsuEffect;

impl NinjutsuEffect {
    pub fn new() -> Self {
        Self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, PartialEq, TagKeyWalk)]
pub struct RegenerateEffect<E = ()> {
    pub target: ChooseSpec,
    pub duration: Until,
    pub follow_up_effects: Vec<E>,
    /// The player a follow-up's "that player" names, resolved when the shield
    /// is created ("Choose target opponent. Regenerate this creature. When it
    /// regenerates this way, that player may draw a card."). The follow-up
    /// runs later in the shield's replacement program, which has none of the
    /// creating resolution's targets, so it reads that player as the iterated
    /// player of a one-player loop.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub follow_up_player: Option<PlayerFilter>,
    /// "The next time target land would be destroyed this turn, remove all
    /// damage marked on it instead." (Pyramids): a one-shot destruction
    /// replacement that only removes damage. It is not regeneration, so it
    /// neither taps nor removes from combat and "can't be regenerated" does
    /// not stop it. Appended with a serde default; omitted from Debug when
    /// false so existing regeneration output is unchanged.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "std::ops::Not::not"))]
    pub remove_damage_only: bool,
    /// Ordinary described replacement; it carries no regeneration identity.
    #[cfg_attr(feature = "serde", serde(default))]
    pub ordinary_destruction_replacement: bool,
}

impl<E: std::fmt::Debug> std::fmt::Debug for RegenerateEffect<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut debug = f.debug_struct("RegenerateEffect");
        debug
            .field("target", &self.target)
            .field("duration", &self.duration)
            .field("follow_up_effects", &self.follow_up_effects)
            .field("follow_up_player", &self.follow_up_player);
        if self.ordinary_destruction_replacement { debug.field("ordinary_destruction_replacement", &true); }
        if self.remove_damage_only {
            debug.field("remove_damage_only", &self.remove_damage_only);
        }
        debug.finish()
    }
}

impl<E> RegenerateEffect<E> {
    /// Result id of the regeneration replacement's own instruction (the
    /// damage removal). A follow-up "When it regenerates this way, ..."
    /// is a reflexive trigger keyed to it (CR 701.19, 603.12): it triggers
    /// only when this shield actually replaced a destruction.
    pub const SHIELD_USED_ID: crate::effect::EffectId = crate::effect::EffectId(0xFFFF_FE00);

    pub fn new(target: ChooseSpec, duration: Until) -> Self {
        Self {
            target,
            duration,
            follow_up_effects: Vec::new(),
            follow_up_player: None,
            remove_damage_only: false,
            ordinary_destruction_replacement: false,
        }
    }

    pub fn source(duration: Until) -> Self {
        Self::new(ChooseSpec::Source, duration)
    }

    pub fn target_creature(duration: Until) -> Self {
        Self::new(ChooseSpec::creature(), duration)
    }

    pub fn with_follow_up_effects(mut self, effects: Vec<E>) -> Self {
        self.follow_up_effects = effects;
        self
    }

    pub fn with_follow_up_player(mut self, player: Option<PlayerFilter>) -> Self {
        self.follow_up_player = player;
        self
    }

    pub fn with_ordinary_destruction_replacement(mut self, ordinary: bool) -> Self {
        self.ordinary_destruction_replacement = ordinary;
        self
    }

    pub fn with_remove_damage_only(mut self, remove_damage_only: bool) -> Self {
        self.remove_damage_only = remove_damage_only;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct AddManaFromCommanderColorIdentityEffect {
    pub amount: Value,
    pub player: PlayerFilter,
}

impl AddManaFromCommanderColorIdentityEffect {
    pub fn new(amount: impl Into<Value>, player: PlayerFilter) -> Self {
        Self {
            amount: amount.into(),
            player,
        }
    }

    pub fn you(amount: impl Into<Value>) -> Self {
        Self::new(amount, PlayerFilter::You)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, PartialEq, TagKeyWalk, Hash)]
pub struct AddManaOfAnyColorEffect {
    pub amount: Value,
    pub player: PlayerFilter,
    pub available_colors: Option<Vec<Color>>,
    pub distinct_colors: bool,
    /// "in any combination of its colors" (Omnath, Locus of All): the colors
    /// available are those of the objects matching this filter as the effect
    /// resolves. No matching colored object means no mana is added.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub available_colors_among: Option<ObjectFilter>,
    /// "one mana of any color chosen as you drafted cards named <name>"
    /// (Paliano, the High City): the colors available are those the
    /// controller chose while drafting cards with this name (CR 905.2
    /// draft-matters text). No such colors means no mana is added. Appended
    /// with a serde default; omitted from Debug when absent.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub available_colors_chosen_while_drafting_named: Option<String>,
    /// "one mana of either of the circled colors" (Cryptic Spires): the
    /// colors available are those recorded for the source card as its owner
    /// built their deck ("As you create your deck, circle two of the colors
    /// below."), read by the source's stable identity. Appended with a serde
    /// default; omitted from Debug when false.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "std::ops::Not::not"))]
    pub available_colors_chosen_at_deck_construction: bool,
}

impl std::fmt::Debug for AddManaOfAnyColorEffect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut debug = f.debug_struct("AddManaOfAnyColorEffect");
        debug
            .field("amount", &self.amount)
            .field("player", &self.player)
            .field("available_colors", &self.available_colors)
            .field("distinct_colors", &self.distinct_colors)
            .field("available_colors_among", &self.available_colors_among);
        if let Some(card_name) = &self.available_colors_chosen_while_drafting_named {
            debug.field("available_colors_chosen_while_drafting_named", card_name);
        }
        if self.available_colors_chosen_at_deck_construction {
            debug.field("available_colors_chosen_at_deck_construction", &true);
        }
        debug.finish()
    }
}

impl AddManaOfAnyColorEffect {
    pub fn new(amount: impl Into<Value>, player: PlayerFilter) -> Self {
        Self {
            amount: amount.into(),
            player,
            available_colors: None,
            distinct_colors: false,
            available_colors_among: None,
            available_colors_chosen_while_drafting_named: None,
            available_colors_chosen_at_deck_construction: false,
        }
    }

    pub fn distinct(amount: impl Into<Value>, player: PlayerFilter) -> Self {
        Self {
            amount: amount.into(),
            player,
            available_colors: None,
            distinct_colors: true,
            available_colors_among: None,
            available_colors_chosen_while_drafting_named: None,
            available_colors_chosen_at_deck_construction: false,
        }
    }

    pub fn restricted(
        amount: impl Into<Value>,
        player: PlayerFilter,
        available_colors: Vec<Color>,
    ) -> Self {
        Self {
            amount: amount.into(),
            player,
            available_colors: Some(available_colors),
            distinct_colors: false,
            available_colors_among: None,
            available_colors_chosen_while_drafting_named: None,
            available_colors_chosen_at_deck_construction: false,
        }
    }

    pub fn restricted_distinct(
        amount: impl Into<Value>,
        player: PlayerFilter,
        available_colors: Vec<Color>,
    ) -> Self {
        Self {
            amount: amount.into(),
            player,
            available_colors: Some(available_colors),
            distinct_colors: true,
            available_colors_among: None,
            available_colors_chosen_while_drafting_named: None,
            available_colors_chosen_at_deck_construction: false,
        }
    }

    pub fn you(amount: impl Into<Value>) -> Self {
        Self::new(amount, PlayerFilter::You)
    }

    /// Mana in any combination of the colors of the objects matching
    /// `filter` ("add three mana in any combination of its colors").
    pub fn among(amount: impl Into<Value>, player: PlayerFilter, filter: ObjectFilter) -> Self {
        let mut effect = Self::new(amount, player);
        effect.available_colors_among = Some(filter);
        effect
    }

    /// Mana of any color the controller chose while drafting cards named
    /// `card_name` ("any color chosen as you drafted cards named ...").
    pub fn with_colors_chosen_while_drafting_named(
        mut self,
        card_name: impl Into<String>,
    ) -> Self {
        self.available_colors_chosen_while_drafting_named = Some(card_name.into());
        self
    }

    /// Mana of either color recorded for the source card at deck
    /// construction ("one mana of either of the circled colors").
    pub fn with_colors_chosen_at_deck_construction(mut self) -> Self {
        self.available_colors_chosen_at_deck_construction = true;
        self
    }

    pub fn you_distinct(amount: impl Into<Value>) -> Self {
        Self::distinct(amount, PlayerFilter::You)
    }

    pub fn you_restricted(amount: impl Into<Value>, available_colors: Vec<Color>) -> Self {
        Self::restricted(amount, PlayerFilter::You, available_colors)
    }

    pub fn you_restricted_distinct(amount: impl Into<Value>, available_colors: Vec<Color>) -> Self {
        Self::restricted_distinct(amount, PlayerFilter::You, available_colors)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct AddManaOfAnyOneColorEffect {
    pub amount: Value,
    pub player: PlayerFilter,
}

impl AddManaOfAnyOneColorEffect {
    pub fn new(amount: impl Into<Value>, player: PlayerFilter) -> Self {
        Self {
            amount: amount.into(),
            player,
        }
    }

    pub fn you(amount: impl Into<Value>) -> Self {
        Self::new(amount, PlayerFilter::You)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct AddManaEffect {
    pub mana: Vec<ManaSymbol>,
    pub player: PlayerFilter,
}

impl AddManaEffect {
    pub fn new(mana: Vec<ManaSymbol>, player: PlayerFilter) -> Self {
        Self { mana, player }
    }

    pub fn you(mana: Vec<ManaSymbol>) -> Self {
        Self::new(mana, PlayerFilter::You)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, TagKeyWalk, Hash)]
pub struct RenownEffect {
    pub amount: u32,
}

impl RenownEffect {
    pub const fn new(amount: u32) -> Self {
        Self { amount }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub struct SolveCaseEffect;

impl SolveCaseEffect {
    pub const fn new() -> Self {
        Self
    }
}

/// "[Cost]: Level N" — the source Class gains level N (CR 716.2a). Class
/// levels are a designation, not counters (CR 716.2b, 716.4).
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, TagKeyWalk, Hash)]
pub struct SetClassLevelEffect {
    pub level: u32,
}

impl SetClassLevelEffect {
    pub const fn new(level: u32) -> Self {
        Self { level }
    }
}

/// The game's day/night designation an effect sets (CR 731).
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum DayNightDesignation {
    Day,
    Night,
}

/// "It becomes day." / "It becomes night." (CR 731.2-731.3). Making it day
/// while it's already day (or night while night) changes nothing and is not
/// "day becomes night" / "night becomes day".
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, TagKeyWalk, Hash)]
pub struct SetDayNightEffect {
    pub designation: DayNightDesignation,
}

impl SetDayNightEffect {
    pub const fn new(designation: DayNightDesignation) -> Self {
        Self { designation }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct BolsterEffect {
    pub amount: u32,
    /// A resolving quantity; fixed legacy payloads omit this field.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub amount_value: Option<Value>,
}

impl BolsterEffect {
    pub fn new(amount: u32) -> Self {
        Self { amount, amount_value: None }
    }

    pub fn with_value(amount: Value) -> Self {
        Self { amount: 0, amount_value: Some(amount) }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct FlipEffect {
    pub target: ChooseSpec,
}

impl FlipEffect {
    pub fn new(target: ChooseSpec) -> Self {
        Self { target }
    }

    pub fn source() -> Self {
        Self::new(ChooseSpec::Source)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct LoseTheGameEffect {
    pub player: PlayerFilter,
}

impl LoseTheGameEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }

    pub fn you() -> Self {
        Self::new(PlayerFilter::You)
    }

    pub fn opponent() -> Self {
        Self::new(PlayerFilter::Opponent)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ChooseColorEffect {
    pub chooser: PlayerFilter,
    /// "Choose a color from among <objects>": only colors some matching
    /// object has may be chosen.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub among: Option<ObjectFilter>,
}

impl ChooseColorEffect {
    pub fn new(chooser: PlayerFilter) -> Self {
        Self { chooser, among: None }
    }

    pub fn among(chooser: PlayerFilter, filter: ObjectFilter) -> Self {
        Self { chooser, among: Some(filter) }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ChooseLandTypeEffect {
    pub chooser: PlayerFilter,
    pub exclude_basic: bool,
    /// "choose a basic land type" (Giant Slug): only the five basic land
    /// types are offered (CR 205.3i).
    #[cfg_attr(feature = "serde", serde(default))]
    pub basic_only: bool,
}

impl ChooseLandTypeEffect {
    pub fn new(chooser: PlayerFilter, exclude_basic: bool) -> Self {
        Self {
            chooser,
            exclude_basic,
            basic_only: false,
        }
    }

    pub fn basic_only(mut self) -> Self {
        self.basic_only = true;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ChooseCreatureTypeEffect {
    pub chooser: PlayerFilter,
    pub excluded_subtypes: Vec<Subtype>,
    pub family: crate::types::SubtypeFamily,
    /// Restrict the choice to these subtypes; empty means every type in the family.
    #[cfg_attr(feature = "serde", serde(default))]
    pub allowed_subtypes: Vec<Subtype>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub secretly: bool,
    /// "Note a creature type that hasn't been noted for this Saga" (Long
    /// List of the Ents): types already noted for the source are excluded,
    /// and the choice is added to the source's noted set.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "std::ops::Not::not"))]
    pub note_for_source: bool,
}

impl ChooseCreatureTypeEffect {
    pub fn new(chooser: PlayerFilter, excluded_subtypes: Vec<Subtype>) -> Self {
        Self {
            chooser,
            excluded_subtypes,
            allowed_subtypes: Vec::new(),
            secretly: false,
            family: crate::types::SubtypeFamily::Creature,
            note_for_source: false,
        }
    }

    pub fn for_family(chooser: PlayerFilter, family: crate::types::SubtypeFamily) -> Self {
        Self {
            chooser,
            excluded_subtypes: Vec::new(),
            allowed_subtypes: Vec::new(),
            secretly: false,
            family,
            note_for_source: false,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum CoinFace {
    Heads,
    Tails,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum CoinFlipKind {
    Called,
    FaceOnly,
}

/// An additional stopping condition for successive called flips. A loss always
/// stops the instruction; this policy never changes a simultaneous fixed batch.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum CoinFlipStopCondition {
    /// Ask the actual flipper after each retained win, including beyond rewards.
    ChooseToStop,
    /// Stop after the independently resolved count, or the first loss.
    CountReached,
}

/// An explicit instruction-wide consequence of losing a retained called flip.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum CoinFlipLossAction {
    /// The resolving spell has no further effect, including appended text.
    StopResolution,
}

/// The retained result groups of one coin associated with each opponent.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct CoinFlipOpponentTags {
    pub won: TagKey,
    pub lost: TagKey,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct FlipCoinEffect {
    #[cfg_attr(feature = "serde", serde(default = "single_coin_count"))]
    pub count: u32,
    pub player: PlayerFilter,
    pub kind: CoinFlipKind,
    pub forced_face: Option<CoinFace>,
    pub forced_winner: Option<PlayerFilter>,
    pub forced_loser: Option<PlayerFilter>,
    /// Each retained flip is a fresh batch until an actual loss ends the process.
    #[cfg_attr(feature = "serde", serde(default))]
    pub repeat_until_loss: bool,
    #[cfg_attr(feature = "serde", serde(default))]
    pub opponent_results: Option<CoinFlipOpponentTags>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub count_value: Option<Value>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub stop_condition: Option<CoinFlipStopCondition>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub loss_action: Option<CoinFlipLossAction>,
}

fn single_coin_count() -> u32 {
    1
}

impl FlipCoinEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self {
            repeat_until_loss: false,
            stop_condition: None,
            loss_action: None,
            opponent_results: None,
            count_value: None,
            count: 1,
            player,
            kind: CoinFlipKind::Called,
            forced_face: None,
            forced_winner: None,
            forced_loser: None,
        }
    }

    pub fn face_only(player: PlayerFilter) -> Self {
        Self {
            repeat_until_loss: false,
            stop_condition: None,
            loss_action: None,
            opponent_results: None,
            count_value: None,
            count: 1,
            player,
            kind: CoinFlipKind::FaceOnly,
            forced_face: None,
            forced_winner: None,
            forced_loser: None,
        }
    }

    pub fn with_forced_face(mut self, face: CoinFace) -> Self {
        self.forced_face = Some(face);
        self
    }

    pub fn with_forced_winner(mut self, winner: PlayerFilter) -> Self {
        self.forced_winner = Some(winner);
        self
    }

    pub fn with_forced_loser(mut self, loser: PlayerFilter) -> Self {
        self.forced_loser = Some(loser);
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct SetLifeTotalEffect {
    pub amount: Value,
    pub player: PlayerFilter,
}

impl SetLifeTotalEffect {
    pub fn new(amount: impl Into<Value>, player: PlayerFilter) -> Self {
        Self {
            amount: amount.into(),
            player,
        }
    }

    pub fn you(amount: impl Into<Value>) -> Self {
        Self::new(amount, PlayerFilter::You)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ExchangeLifeTotalsEffect {
    pub player1: PlayerFilter,
    pub player2: PlayerFilter,
}

impl ExchangeLifeTotalsEffect {
    pub fn new(player1: PlayerFilter, player2: PlayerFilter) -> Self {
        Self { player1, player2 }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct DoubleManaPoolEffect {
    pub player: PlayerFilter,
}

impl DoubleManaPoolEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct EmptyManaPoolEffect {
    pub player: PlayerFilter,
}

impl EmptyManaPoolEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }
}

/// "<player> activates a mana ability of each land they control" (Drain
/// Power, Pygmy Hippo): for each land that player controls, they choose one of
/// its mana abilities whose costs they can pay and activate it (CR 605.3a).
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ActivateManaAbilityOfEachLandEffect {
    pub player: PlayerFilter,
}

impl ActivateManaAbilityOfEachLandEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct EndTurnEffect {
    pub player: PlayerFilter,
}

impl EndTurnEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }

    pub fn you() -> Self {
        Self::new(PlayerFilter::You)
    }
}

/// Ends the current combat phase using the ordered CR 724.2 procedure.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk)]
pub struct EndCombatPhaseEffect;

/// "This turn, instead of declaring blockers, each defending player chooses
/// any number of creatures they control and divides them into a number of
/// piles equal to the number of attacking creatures for whom that player is
/// the defending player. Creatures those players control that can block
/// additional creatures may likewise be put into additional piles. Assign
/// each pile to a different one of those attacking creatures at random. Each
/// creature in a pile that can block the creature that pile is assigned to
/// does so." (Camouflage): this turn's declare-blockers step (CR 509.1) is
/// replaced by that procedure.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk)]
pub struct DeclareBlockersByRandomPilesThisTurnEffect;

impl DeclareBlockersByRandomPilesThisTurnEffect {
    pub const fn new() -> Self {
        Self
    }
}

impl EndCombatPhaseEffect {
    pub const fn new() -> Self {
        Self
    }
}

/// Restarts the game, optionally exempting a set of cards from the restart.
///
/// The exempt set remains in exile while every other physical card involved
/// in the game is returned to its appropriate new-game starting zone. The
/// effect reports the exempt cards as its affected objects so a following
/// tagged instruction can continue to act on them after the restart.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Default, TagKeyWalk, Hash)]
pub struct RestartGameEffect {
    pub cards_left_in_exile: Option<ChooseSpec>,
    /// Oracle-facing source wording for an "exiled with ..." exemption.
    /// Runtime identity is carried by the tagged constraint in the choose
    /// spec; this field is presentation metadata only.
    pub source_surface: Option<SourceReferenceSurface>,
}

impl RestartGameEffect {
    pub fn new(cards_left_in_exile: Option<ChooseSpec>) -> Self {
        Self {
            cards_left_in_exile,
            source_surface: None,
        }
    }

    pub fn with_source_surface(mut self, source_surface: SourceReferenceSurface) -> Self {
        self.source_surface = Some(source_surface);
        self
    }
}

/// Reverses the game's normal turn order without changing the active player.
///
/// Turn advancement and priority ordering derive from the shared turn-order
/// sequence, so this single state transition applies to multiplayer games and
/// remains a no-op in practice for one- and two-player games.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub struct ReverseTurnOrderEffect;

impl ReverseTurnOrderEffect {
    pub const fn new() -> Self {
        Self
    }
}

/// Suspends the current game and creates a completely isolated child game.
///
/// `nonwinner_effects` are continuation effects executed in the resumed parent
/// once for each participant who did not win the child game. They are part of
/// the creating instruction, rather than effects that exist inside the child.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Default, TagKeyWalk)]
pub struct PlaySubgameEffect<E> {
    pub nonwinner_effects: Vec<E>,
}

impl<E> PlaySubgameEffect<E> {
    pub fn new(nonwinner_effects: Vec<E>) -> Self {
        Self { nonwinner_effects }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct SkipTurnEffect {
    pub player: PlayerFilter,
}

impl SkipTurnEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }

    pub fn you() -> Self {
        Self::new(PlayerFilter::You)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct SkipDrawStepEffect {
    pub player: PlayerFilter,
}

impl SkipDrawStepEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }

    pub fn you() -> Self {
        Self::new(PlayerFilter::You)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct SkipNextCombatPhaseThisTurnEffect {
    pub player: PlayerFilter,
}

impl SkipNextCombatPhaseThisTurnEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct AdditionalLandPlaysEffect {
    pub count: Value,
    pub player: PlayerFilter,
    pub duration: Until,
}

impl AdditionalLandPlaysEffect {
    pub fn new(count: impl Into<Value>, player: PlayerFilter, duration: Until) -> Self {
        Self {
            count: count.into(),
            player,
            duration,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct BecomeMonarchEffect {
    pub player: PlayerFilter,
}

impl BecomeMonarchEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }

    pub fn you() -> Self {
        Self::new(PlayerFilter::You)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct RingTemptsYouEffect {
    pub player: PlayerFilter,
}

impl RingTemptsYouEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }

    pub fn you() -> Self {
        Self::new(PlayerFilter::You)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct VentureIntoDungeonEffect {
    pub player: PlayerFilter,
    pub undercity_if_no_active: bool,
    #[cfg_attr(feature = "serde", serde(default))]
    pub descriptive: bool,
}

impl VentureIntoDungeonEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self {
            player,
            undercity_if_no_active: false,
            descriptive: false,
        }
    }

    pub fn via_initiative(player: PlayerFilter) -> Self {
        Self {
            player,
            undercity_if_no_active: true,
            descriptive: false,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct TakeInitiativeEffect {
    pub player: PlayerFilter,
}

impl TakeInitiativeEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }

    pub fn you() -> Self {
        Self::new(PlayerFilter::You)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct PoisonCountersEffect {
    pub count: Value,
    pub player: PlayerFilter,
}

impl PoisonCountersEffect {
    pub fn new(count: impl Into<Value>, player: PlayerFilter) -> Self {
        Self {
            count: count.into(),
            player,
        }
    }

    pub fn you(count: impl Into<Value>) -> Self {
        Self::new(count, PlayerFilter::You)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ControlCombatChoicesThisTurnEffect {
    pub attackers: bool,
    pub blockers: bool,
    pub this_combat: bool,
}

impl ControlCombatChoicesThisTurnEffect {
    pub fn new(attackers: bool, blockers: bool) -> Self {
        Self::new_with_surface(attackers, blockers, false)
    }

    pub fn new_with_surface(attackers: bool, blockers: bool, this_combat: bool) -> Self {
        Self {
            attackers,
            blockers,
            this_combat,
        }
    }
}

/// An authored arithmetic operation on a die result, never an extra roll or mana action.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub enum DieResultModifier {
    Add(Value),
    Subtract(Value),
}

impl DieResultModifier {
    pub fn value(&self) -> &Value {
        match self { Self::Add(value) | Self::Subtract(value) => value }
    }

    pub fn value_mut(&mut self) -> &mut Value {
        match self { Self::Add(value) | Self::Subtract(value) => value }
    }
}

/// "roll five six-sided dice and store those results on it" (Centaur of
/// Attention): `player` rolls `count` dice with `sides` sides at once
/// (CR 706.1) and the results are kept on the source object for as long as it
/// remains that object (CR 400.7).
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct RollAndStoreDieResultsEffect {
    pub player: PlayerFilter,
    pub count: u32,
    pub sides: u32,
}

impl RollAndStoreDieResultsEffect {
    pub fn new(player: PlayerFilter, count: u32, sides: u32) -> Self {
        Self { player, count, sides }
    }
}

/// "you may reroll any number of this creature's stored results" (Centaur of
/// Attention): `player` chooses any number of the results stored on the
/// source, rolls that many dice of the stored size at once and the new
/// results replace the chosen ones.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct RerollStoredDieResultsEffect {
    pub player: PlayerFilter,
}

impl RerollStoredDieResultsEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct RollDieEffect {
    pub player: PlayerFilter,
    pub sides: u32,
    pub die_text: Option<String>,
    /// Arithmetic performed on this completed roll, after physical die choices.
    #[cfg_attr(feature = "serde", serde(default))]
    pub result_modifier: Option<DieResultModifier>,
}

impl RollDieEffect {
    pub fn new(player: PlayerFilter, sides: u32) -> Self {
        Self {
            player,
            sides,
            die_text: None,
            result_modifier: None,
        }
    }

    pub fn new_with_die_text(player: PlayerFilter, sides: u32, die_text: Option<String>) -> Self {
        Self {
            player,
            sides,
            die_text,
            result_modifier: None,
        }
    }
}

/// "Roll the planar die." (Fractured Powerstone): an effect-driven planar die
/// roll (CR 901.9, 901.10). It does not increase the cost of voluntary rolls,
/// and outside a Planechase game there is no planar die, so nothing happens.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct RollPlanarDieEffect {
    pub player: PlayerFilter,
}

impl RollPlanarDieEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct RollDiceChooseResultEffect {
    pub player: PlayerFilter,
    pub count: u32,
    pub sides: u32,
    pub die_text: Option<String>,
    /// "... and ignore the lower roll": the result is the highest roll,
    /// with no choice (Berserker's Frenzy).
    #[cfg_attr(feature = "serde", serde(default))]
    pub ignore_lower: bool,
    /// "Roll X d6" / "roll two six-sided dice" read as "the total of those
    /// results": the result is the sum of every retained roll, with no choice
    /// (Neverwinter Hydra, Pair o' Dice Lost).
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "serialized_bool_is_false")
    )]
    pub total: bool,
    /// A dynamic number of dice ("roll X d6"); replaces `count` when present.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub count_value: Option<Value>,
    /// "Roll a six-sided die twice. ... the first result ... the second
    /// result" (Vedalken Squirrel-Whacker): nothing is chosen; the first
    /// roll is the result and the second is the other result.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "serialized_bool_is_false")
    )]
    pub in_order: bool,
}

impl RollDiceChooseResultEffect {
    pub fn new(player: PlayerFilter, count: u32, sides: u32) -> Self {
        Self {
            player,
            count,
            sides,
            die_text: None,
            ignore_lower: false,
            total: false,
            count_value: None,
            in_order: false,
        }
    }

    pub fn new_with_die_text(
        player: PlayerFilter,
        count: u32,
        sides: u32,
        die_text: Option<String>,
    ) -> Self {
        Self {
            player,
            count,
            sides,
            die_text,
            ignore_lower: false,
            total: false,
            count_value: None,
            in_order: false,
        }
    }

    /// Keep the highest roll instead of choosing one.
    pub fn with_ignore_lower(mut self, ignore_lower: bool) -> Self {
        self.ignore_lower = ignore_lower;
        self
    }

    /// The result is the total of all rolls; `count_value` (when present)
    /// is the dynamic number of dice.
    pub fn with_total(mut self, count_value: Option<Value>) -> Self {
        self.total = true;
        self.count_value = count_value;
        self
    }

    /// The first roll is the result and the second the other result.
    pub fn with_in_order(mut self, in_order: bool) -> Self {
        self.in_order = in_order;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct EmitGiftGivenEffect {
    pub recipient: PlayerFilter,
}

impl EmitGiftGivenEffect {
    pub fn new(recipient: PlayerFilter) -> Self {
        Self { recipient }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ChooseNamedOptionEffect {
    pub chooser: PlayerFilter,
    pub options: Vec<String>,
}

impl ChooseNamedOptionEffect {
    pub fn new(chooser: PlayerFilter, options: Vec<String>) -> Self {
        Self { chooser, options }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct SkipCombatPhasesEffect {
    pub player: PlayerFilter,
}

impl SkipCombatPhasesEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct SkipMainPhasesThisTurnEffect {
    pub player: PlayerFilter,
}

impl SkipMainPhasesThisTurnEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct SkipCombatPhasesThisTurnEffect {
    pub player: PlayerFilter,
}

impl SkipCombatPhasesThisTurnEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ExchangeZonesEffect {
    pub player: PlayerFilter,
    pub zone1: crate::zone::Zone,
    pub zone2: crate::zone::Zone,
}

impl ExchangeZonesEffect {
    pub fn new(player: PlayerFilter, zone1: crate::zone::Zone, zone2: crate::zone::Zone) -> Self {
        Self {
            player,
            zone1,
            zone2,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Default, TagKeyWalk, Hash)]
#[cfg_attr(feature = "serde", serde(from = "UnitOrDescriptiveEffectWire"))]
pub struct AuraSwapEffect { pub descriptive: bool }

impl AuraSwapEffect {
    pub fn new() -> Self { Self { descriptive: false } }
    pub fn exchange_source_with_hand_aura() -> Self { Self { descriptive: true } }
}
#[cfg(feature = "serde")]
impl From<UnitOrDescriptiveEffectWire> for AuraSwapEffect {
    fn from(value: UnitOrDescriptiveEffectWire) -> Self {
        match value { UnitOrDescriptiveEffectWire::Legacy(()) => Self::new(), UnitOrDescriptiveEffectWire::Definition { descriptive } => Self { descriptive } }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ExchangeValuesEffect {
    pub left: ExchangeValueOperand,
    pub right: ExchangeValueOperand,
    pub duration: Until,
}

impl ExchangeValuesEffect {
    pub fn new(left: ExchangeValueOperand, right: ExchangeValueOperand, duration: Until) -> Self {
        Self {
            left,
            right,
            duration,
        }
    }
}

/// Where an effect gets the set of mana types a player may choose from.
///
/// `MatchingLandsCouldProduce` is prospective. `TriggeringEventProduced`
/// consumes the mana symbols captured by the event that caused the ability to
/// trigger instead of recalculating the source's current capabilities.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk)]
pub enum ManaTypeSource {
    #[default]
    MatchingLandsCouldProduce,
    TriggeringEventProduced,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct AddManaOfLandProducedTypesEffect {
    pub amount: Value,
    pub player: PlayerFilter,
    pub land_filter: ObjectFilter,
    pub allow_colorless: bool,
    pub same_type: bool,
    pub mana_type_source: ManaTypeSource,
}

impl AddManaOfLandProducedTypesEffect {
    pub fn new(
        amount: impl Into<Value>,
        player: PlayerFilter,
        land_filter: ObjectFilter,
        allow_colorless: bool,
        same_type: bool,
    ) -> Self {
        Self {
            amount: amount.into(),
            player,
            land_filter,
            allow_colorless,
            same_type,
            mana_type_source: ManaTypeSource::MatchingLandsCouldProduce,
        }
    }

    pub fn from_triggering_event(
        amount: impl Into<Value>,
        player: PlayerFilter,
        land_filter: ObjectFilter,
        allow_colorless: bool,
        same_type: bool,
    ) -> Self {
        Self {
            amount: amount.into(),
            player,
            land_filter,
            allow_colorless,
            same_type,
            mana_type_source: ManaTypeSource::TriggeringEventProduced,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct TagTriggeringDamageTargetEffect {
    pub tag: TagKey,
}

impl TagTriggeringDamageTargetEffect {
    pub fn new(tag: impl Into<TagKey>) -> Self {
        Self { tag: tag.into() }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ConvertEffect {
    pub target: ChooseSpec,
}

impl ConvertEffect {
    pub fn new(target: ChooseSpec) -> Self {
        Self { target }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct PutStickerEffect {
    pub target: ChooseSpec,
    pub action: crate::event_model::KeywordActionKind,
    /// "an ability sticker with ticket cost X or less" (Pin Collection).
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub max_ticket_cost: Option<Value>,
    /// "without paying that sticker's ticket cost".
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "serialized_bool_is_false")
    )]
    pub without_paying_ticket_cost: bool,
}

/// Unlock a locked door of a Room matching `room_filter` during resolution.
/// With `allow_lock`, the player instead chooses any door of the Room and
/// toggles it: "lock or unlock a door of target Room you control"
/// (CR 709.5c, CR 709.5f).
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct UnlockRoomDoorEffect {
    pub player: PlayerFilter,
    pub room_filter: ObjectFilter,
    #[cfg_attr(feature = "serde", serde(default))]
    pub allow_lock: bool,
}

impl UnlockRoomDoorEffect {
    pub fn new(player: PlayerFilter, room_filter: ObjectFilter) -> Self {
        Self {
            player,
            room_filter,
            allow_lock: false,
        }
    }

    pub fn with_allow_lock(mut self, allow_lock: bool) -> Self {
        self.allow_lock = allow_lock;
        self
    }
}

impl PutStickerEffect {
    pub fn new(target: ChooseSpec, action: crate::event_model::KeywordActionKind) -> Self {
        Self {
            target,
            action,
            max_ticket_cost: None,
            without_paying_ticket_cost: false,
        }
    }

    /// The sticker's ticket-cost cap and whether its ticket cost is waived.
    pub fn with_ticket_terms(
        mut self,
        max_ticket_cost: Option<Value>,
        without_paying_ticket_cost: bool,
    ) -> Self {
        self.max_ticket_cost = max_ticket_cost;
        self.without_paying_ticket_cost = without_paying_ticket_cost;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, PartialEq, TagKeyWalk)]
pub struct ReorderGraveyardEffect {
    pub player: PlayerFilter,
    /// "Reorder your graveyard at random" (Search for Survivors): a random
    /// permutation rather than the player's chosen order.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "std::ops::Not::not"))]
    pub at_random: bool,
}

impl std::fmt::Debug for ReorderGraveyardEffect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut debug = f.debug_struct("ReorderGraveyardEffect");
        debug.field("player", &self.player);
        // Absent randomness keeps the historical Debug bytes.
        if self.at_random {
            debug.field("at_random", &self.at_random);
        }
        debug.finish()
    }
}

impl ReorderGraveyardEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self {
            player,
            at_random: false,
        }
    }

    pub fn at_random(player: PlayerFilter) -> Self {
        Self {
            player,
            at_random: true,
        }
    }

    pub fn you() -> Self {
        Self::new(PlayerFilter::You)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ExtraTurnEffect {
    pub player: PlayerFilter,
}

impl ExtraTurnEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }

    pub fn you() -> Self {
        Self::new(PlayerFilter::You)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ExtraTurnAfterNextTurnEffect {
    pub player: PlayerFilter,
}

impl ExtraTurnAfterNextTurnEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum AdditionalPhase {
    Combat,
    Main,
    /// "an additional beginning phase" (Sphinx of the Second Sun): untap,
    /// upkeep, and draw steps (CR 500.8).
    Beginning,
}

/// A step that an effect adds to the current turn (CR 500.10).
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum AdditionalStepKind {
    Untap,
    Upkeep,
    Draw,
    End,
}

/// Where an added step goes relative to the step or phase in which the
/// effect resolves.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum AdditionalStepAnchor {
    /// "after this step": directly after the current step.
    AfterThisStep,
    /// "after this phase": each added step is its own phase directly after
    /// the current phase (CR 500.10).
    AfterThisPhase,
}

/// "You get an additional upkeep step after this step" / "there is an
/// additional end step after this step" (CR 500.10).
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct AdditionalStepsEffect {
    pub step: AdditionalStepKind,
    pub count: Value,
    pub anchor: AdditionalStepAnchor,
    /// CR 500.10a: a player who "gets" an additional step gets it only
    /// during their own turn. `None` is the impersonal "there is" form.
    pub player: Option<PlayerFilter>,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, TagKeyWalk, Hash)]
pub struct AdditionalPhasesEffect {
    pub phases: Vec<AdditionalPhase>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub after_main_phase: bool,
}

impl AdditionalPhasesEffect {
    pub fn new(phases: Vec<AdditionalPhase>) -> Self {
        Self {
            phases,
            after_main_phase: false,
        }
    }

    pub fn combat() -> Self {
        Self::new(vec![AdditionalPhase::Combat])
    }

    pub fn combat_then_main() -> Self {
        Self::new(vec![AdditionalPhase::Combat, AdditionalPhase::Main])
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct TagTriggeringObjectEffect {
    pub tag: TagKey,
}

impl TagTriggeringObjectEffect {
    pub fn new(tag: impl Into<TagKey>) -> Self {
        Self { tag: tag.into() }
    }
}

/// Tags the cards spliced onto a spell (CR 702.47): "a card spliced onto
/// that spell". The spliced cards stay in their owner's hand; the capture is
/// read from the spell's stack entry, so lowering places it before any
/// instruction that removes that spell from the stack.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct TagSplicedCardsEffect {
    pub spell: ChooseSpec,
    pub tag: TagKey,
}

/// Tags the source of the most recent damage event this turn matching
/// `query` ("the last red instant or sorcery spell that dealt damage to you
/// this turn"), as its characteristics were when it dealt that damage. The
/// tag is empty when no damage this turn matches.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct TagLastDamageSourceEffect {
    pub query: crate::DamageHistoryQuery,
    pub tag: TagKey,
}

impl TagLastDamageSourceEffect {
    pub fn new(query: crate::DamageHistoryQuery, tag: impl Into<TagKey>) -> Self {
        Self {
            query,
            tag: tag.into(),
        }
    }
}

impl TagSplicedCardsEffect {
    pub fn new(spell: ChooseSpec, tag: impl Into<TagKey>) -> Self {
        Self {
            spell,
            tag: tag.into(),
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct TagTriggeringSourceEffect {
    pub tag: TagKey,
}

impl TagTriggeringSourceEffect {
    pub fn new(tag: impl Into<TagKey>) -> Self {
        Self { tag: tag.into() }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct TagTriggeringBlockersEffect {
    pub tag: TagKey,
    pub filter: Option<ObjectFilter>,
}

impl TagTriggeringBlockersEffect {
    pub fn new(tag: impl Into<TagKey>, filter: Option<ObjectFilter>) -> Self {
        Self {
            tag: tag.into(),
            filter,
        }
    }
}

/// Tag the attacking creature from the block event that caused a trigger.
///
/// This is the attacking-participant counterpart to
/// [`TagTriggeringBlockersEffect`]. It preserves the exact event identity even
/// when combat state changes before the triggered ability resolves.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct TagTriggeringAttackerEffect {
    pub tag: TagKey,
    pub filter: Option<ObjectFilter>,
}

impl TagTriggeringAttackerEffect {
    pub fn new(tag: impl Into<TagKey>, filter: Option<ObjectFilter>) -> Self {
        Self {
            tag: tag.into(),
            filter,
        }
    }
}

/// Tag the combat participant on the other side of the source's block event.
///
/// When the source is blocking, this tags the attacker. When the source is
/// attacking, this tags the blocker or blockers. This gives an `Either`
/// trigger such as "this creature blocks or becomes blocked" one stable
/// referent for its shared "that creature" body.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct TagOtherBlockParticipantEffect {
    pub tag: TagKey,
    pub filter: Option<ObjectFilter>,
    /// When present, identify the authored combat subject by filter rather
    /// than assuming the resolving ability's source is a participant. This
    /// supports Auras and other external sources that watch an attached or
    /// tagged creature block.
    pub subject_filter: Option<ObjectFilter>,
}

impl TagOtherBlockParticipantEffect {
    pub fn new(tag: impl Into<TagKey>, filter: Option<ObjectFilter>) -> Self {
        Self {
            tag: tag.into(),
            filter,
            subject_filter: None,
        }
    }

    pub fn matching_subject(
        tag: impl Into<TagKey>,
        subject_filter: ObjectFilter,
        other_filter: ObjectFilter,
    ) -> Self {
        Self {
            tag: tag.into(),
            filter: Some(other_filter),
            subject_filter: Some(subject_filter),
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct TagAttachedToSourceEffect {
    pub tag: TagKey,
    /// "When this Aura enters attached to a creature, ... that creature"
    /// (Infinite Reflection): the authored trigger named the captured host by
    /// this card type and the body referred back to it as "that <type>".
    /// Presentation only; never read while resolving.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub entered_attached_host_surface: Option<CardType>,
}

impl TagAttachedToSourceEffect {
    pub fn new(tag: impl Into<TagKey>) -> Self {
        Self {
            tag: tag.into(),
            entered_attached_host_surface: None,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct MoveAllCountersEffect {
    pub from: ChooseSpec,
    pub to: ChooseSpec,
    /// True for an authored move (CR 122.5); false for placement of the
    /// referenced counter collection (including CR 122.8/122.9). Required
    /// in retained payloads: source snapshots cannot determine this intent.
    pub remove_from_source: bool,
}

impl MoveAllCountersEffect {
    pub fn new(from: ChooseSpec, to: ChooseSpec) -> Self {
        Self { from, to, remove_from_source: true }
    }

    pub fn put_referenced(from: ChooseSpec, to: ChooseSpec) -> Self {
        Self { from, to, remove_from_source: false }
    }

    pub fn between_creatures() -> Self {
        Self::new(ChooseSpec::creature(), ChooseSpec::creature())
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct MoveOneCounterEffect {
    pub from: ChooseSpec,
    pub to: ChooseSpec,
}

impl MoveOneCounterEffect {
    pub fn new(from: ChooseSpec, to: ChooseSpec) -> Self {
        Self { from, to }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub enum CounterMoveAmount {
    Exact(Value),
    AnyNumber,
    /// Every counter of the named kind present on each donor at resolution.
    All,
    /// "Move any number of counters from among <donors> onto <recipient>":
    /// zero through all of each counter kind on each donor, of every kind
    /// (the effect's `counter_type` is not consulted).
    AnyNumberOfAnyKind,
    /// "Move a counter of each kind not on <recipient> from <donor> onto
    /// <recipient>" (Goldberry, River-Daughter): exactly one counter of each
    /// kind on the donor that the recipient has none of (the effect's
    /// `counter_type` is not consulted). Appended for wire stability.
    OneOfEachKindAbsentFromRecipient,
    /// "Move one or more counters from <donor> onto <recipient>" (Goldberry,
    /// River-Daughter): like `AnyNumberOfAnyKind`, but at least one counter
    /// must move when any can. Appended for wire stability.
    OneOrMoreOfAnyKind,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct MoveCountersEffect {
    pub counter_type: crate::counter::CounterType,
    pub count: CounterMoveAmount,
    pub from: ChooseSpec,
    pub to: ChooseSpec,
}

impl MoveCountersEffect {
    pub fn new(
        counter_type: crate::counter::CounterType,
        count: impl Into<Value>,
        from: ChooseSpec,
        to: ChooseSpec,
    ) -> Self {
        Self {
            counter_type,
            count: CounterMoveAmount::Exact(count.into()),
            from,
            to,
        }
    }

    /// Choose zero through the number currently available at resolution.
    pub fn any_number(counter_type: crate::counter::CounterType, from: ChooseSpec, to: ChooseSpec) -> Self {
        Self { counter_type, count: CounterMoveAmount::AnyNumber, from, to }
    }

    pub fn all(counter_type: crate::counter::CounterType, from: ChooseSpec, to: ChooseSpec) -> Self {
        Self { counter_type, count: CounterMoveAmount::All, from, to }
    }

    pub fn plus_one_counters(count: impl Into<Value>) -> Self {
        Self::new(
            crate::counter::CounterType::PlusOnePlusOne,
            count,
            ChooseSpec::target(ChooseSpec::creature()),
            ChooseSpec::target(ChooseSpec::creature()),
        )
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ProliferateEffect {
    pub count: Value,
    /// Execute the shared counter-placement procedure without a named action,
    /// its replacement hooks, or its completion event.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "std::ops::Not::not"))]
    pub ordinary_counter_placement: bool,
}

impl ProliferateEffect {
    pub fn new(count: impl Into<Value>) -> Self {
        Self { count: count.into(), ordinary_counter_placement: false }
    }
    pub fn grow_counters_on_chosen_holders() -> Self {
        Self { count: Value::Fixed(1), ordinary_counter_placement: true }
    }
}

impl Default for ProliferateEffect {
    fn default() -> Self {
        Self::new(1)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct WinTheGameEffect {
    pub player: PlayerFilter,
}

impl WinTheGameEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }

    pub fn you() -> Self {
        Self::new(PlayerFilter::You)
    }
}

/// An effect that states that the game is a draw.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub struct DrawTheGameEffect;

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct CastSourceEffect {
    pub without_paying_mana_cost: bool,
    pub require_exile: bool,
    pub cast_as_suspend: bool,
    /// Cast the source's linked transform-like face instead of its current face.
    pub cast_other_face: bool,
    /// "you may cast this card from your graveyard": the permission covers
    /// the card only while it's still in that zone (CR 400.7 — a card that
    /// left is a new object the instruction doesn't name).
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub required_zone: Option<crate::zone::Zone>,
}

impl CastSourceEffect {
    pub fn new() -> Self {
        Self {
            without_paying_mana_cost: false,
            require_exile: false,
            cast_as_suspend: false,
            cast_other_face: false,
            required_zone: None,
        }
    }

    pub fn from_zone(mut self, zone: crate::zone::Zone) -> Self {
        self.required_zone = Some(zone);
        self
    }

    pub fn without_paying_mana_cost(mut self) -> Self {
        self.without_paying_mana_cost = true;
        self
    }

    pub fn require_exile(mut self) -> Self {
        self.require_exile = true;
        self
    }

    pub fn cast_as_suspend(mut self) -> Self {
        self.cast_as_suspend = true;
        self
    }

    pub fn other_face(mut self) -> Self {
        self.cast_other_face = true;
        self
    }
}

impl Default for CastSourceEffect {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct EmitKeywordActionObjectTag {
    pub effect_id: EffectId,
    pub tag: TagKey,
    pub use_affected_memory: bool,
}

impl EmitKeywordActionObjectTag {
    pub fn affected(effect_id: EffectId, tag: impl Into<TagKey>) -> Self {
        Self {
            effect_id,
            tag: tag.into(),
            use_affected_memory: true,
        }
    }

    pub fn chosen(effect_id: EffectId, tag: impl Into<TagKey>) -> Self {
        Self {
            effect_id,
            tag: tag.into(),
            use_affected_memory: false,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct EmitKeywordActionEffect {
    pub action: crate::event_model::KeywordActionKind,
    pub amount: u32,
    pub object_tags: Vec<EmitKeywordActionObjectTag>,
}

impl EmitKeywordActionEffect {
    pub fn new(action: crate::event_model::KeywordActionKind, amount: u32) -> Self {
        Self {
            action,
            amount,
            object_tags: Vec::new(),
        }
    }

    pub fn with_affected_object_memory_tag(
        mut self,
        effect_id: EffectId,
        tag: impl Into<TagKey>,
    ) -> Self {
        self.object_tags
            .push(EmitKeywordActionObjectTag::affected(effect_id, tag));
        self
    }

    pub fn with_chosen_object_memory_tag(
        mut self,
        effect_id: EffectId,
        tag: impl Into<TagKey>,
    ) -> Self {
        self.object_tags
            .push(EmitKeywordActionObjectTag::chosen(effect_id, tag));
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct DiscardHandEffect {
    pub player: PlayerFilter,
}

impl DiscardHandEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }

    pub fn you() -> Self {
        Self::new(PlayerFilter::You)
    }

    pub fn opponent() -> Self {
        Self::new(PlayerFilter::Opponent)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ChooseCardTypeEffect {
    pub chooser: PlayerFilter,
    pub options: Vec<CardType>,
    /// Restrict choices to types occurring on at least this many distinct
    /// matching objects. An empty resulting domain offers no choice.
    #[cfg_attr(feature = "serde", serde(default))]
    pub shared_among: Option<(ObjectFilter, u32)>,
}

impl ChooseCardTypeEffect {
    pub fn new(chooser: PlayerFilter, options: Vec<CardType>) -> Self {
        Self { chooser, options, shared_among: None }
    }

    pub fn shared_among(mut self, filter: ObjectFilter, count: u32) -> Self {
        self.shared_among = Some((filter, count));
        self
    }

    pub fn all_card_types() -> &'static [CardType] {
        CardType::ALL
    }

    pub fn card_type_options(&self) -> Vec<CardType> {
        if self.options.is_empty() {
            CardType::ALL.to_vec()
        } else {
            self.options.clone()
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ChooseCardNameEffect {
    pub chooser: PlayerFilter,
    pub filter: Option<ObjectFilter>,
    pub tag: TagKey,
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Vec::is_empty"))]
    pub options: Vec<String>,
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "std::ops::Not::not"))]
    pub exclude_source_history: bool,
}

impl ChooseCardNameEffect {
    pub fn new(
        chooser: PlayerFilter,
        filter: Option<ObjectFilter>,
        tag: impl Into<TagKey>,
    ) -> Self {
        Self {
            chooser,
            filter,
            tag: tag.into(),
            options: Vec::new(),
            exclude_source_history: false,
        }
    }
}

/// When a player-control effect starts.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum PlayerControlStart {
    /// Starts immediately when the effect resolves.
    Immediate,
    /// Starts at the beginning of the target player's next turn.
    NextTurn,
    /// Starts at the beginning of the target player's next combat phase
    /// (Secret of Bloodbending).
    NextCombatPhase,
    /// Starts when the source spell begins resolving ("you control the player
    /// while that spell is resolving", CR 722). Paired with
    /// [`PlayerControlDuration::UntilSourceFinishesResolving`]; the source is
    /// the stable identity of that spell. Appended for stable indices.
    WhenSourceResolves,
}

/// How long a player-control effect lasts.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum PlayerControlDuration {
    /// Until end of the current turn.
    UntilEndOfTurn,
    /// Through all cleanup steps, until the controlled turn actually ends.
    WholeTurn,
    /// Until the source leaves the battlefield.
    UntilSourceLeaves,
    /// No duration limit.
    Forever,
    /// Through the end of the combat phase in which control began
    /// ("during their next combat phase").
    ThroughCombatPhase,
    /// Until the source spell or ability finishes resolving ("You control
    /// that player until this spell finishes resolving", CR 722.1). Removed by
    /// the stack-resolution owner when that entry completes. Appended for
    /// stable indices.
    UntilSourceFinishesResolving,
}

/// Effect that lets a player control another player's decisions.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ControlPlayerEffect {
    /// Which player is controlled.
    pub player: PlayerFilter,
    /// When control begins.
    pub start: PlayerControlStart,
    /// How long control lasts.
    pub duration: PlayerControlDuration,
    /// Target spec if this effect targets a player.
    pub target_spec: Option<ChooseSpec>,
    /// The controlling player when it is not the effect's controller ("The
    /// first player controls the second player during the second player's
    /// next turn", Cruel Entertainment). `None` means the effect controller.
    #[cfg_attr(feature = "serde", serde(default))]
    pub controller: Option<PlayerFilter>,
}

// Manual Debug keeps the established shape when no explicit controller is set.
impl std::fmt::Debug for ControlPlayerEffect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut debug = f.debug_struct("ControlPlayerEffect");
        debug
            .field("player", &self.player)
            .field("start", &self.start)
            .field("duration", &self.duration)
            .field("target_spec", &self.target_spec);
        if let Some(controller) = &self.controller {
            debug.field("controller", controller);
        }
        debug.finish()
    }
}

impl ControlPlayerEffect {
    /// Create a new control player effect.
    pub fn new(
        player: PlayerFilter,
        start: PlayerControlStart,
        duration: PlayerControlDuration,
    ) -> Self {
        let target_spec = match &player {
            PlayerFilter::Target(inner) => {
                Some(ChooseSpec::target(ChooseSpec::Player((**inner).clone())))
            }
            _ => None,
        };
        Self {
            player,
            start,
            duration,
            target_spec,
            controller: None,
        }
    }

    /// The same control, exercised by `controller` rather than the effect's
    /// controller.
    pub fn controlled_by(mut self, controller: PlayerFilter) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Control a player until end of turn.
    pub fn until_end_of_turn(player: PlayerFilter) -> Self {
        Self::new(
            player,
            PlayerControlStart::Immediate,
            PlayerControlDuration::UntilEndOfTurn,
        )
    }

    /// Control a player during their next turn.
    pub fn during_next_turn(player: PlayerFilter) -> Self {
        Self::new(
            player,
            PlayerControlStart::NextTurn,
            PlayerControlDuration::WholeTurn,
        )
    }

    /// Control a player during their next combat phase.
    pub fn during_next_combat_phase(player: PlayerFilter) -> Self {
        Self::new(
            player,
            PlayerControlStart::NextCombatPhase,
            PlayerControlDuration::ThroughCombatPhase,
        )
    }

    /// Control a player indefinitely.
    pub fn forever(player: PlayerFilter) -> Self {
        Self::new(
            player,
            PlayerControlStart::Immediate,
            PlayerControlDuration::Forever,
        )
    }

    /// Control a player until the source finishes resolving.
    pub fn until_source_finishes_resolving(player: PlayerFilter) -> Self {
        Self::new(
            player,
            PlayerControlStart::Immediate,
            PlayerControlDuration::UntilSourceFinishesResolving,
        )
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "combat prevention targets preserve typed choice specifications inline"
)]
#[derive(TagKeyWalk, Hash)]
pub enum CombatDamagePreventionTarget {
    All,
    Players,
    You,
    From(ChooseSpec),
    /// "combat damage that would be dealt to and dealt by <object>" (Maze of
    /// Ith): both the damage the object would deal and the damage that would
    /// be dealt to it.
    ToAndFrom(ChooseSpec),
}

/// Makes the chosen object assign no combat damage for the specified duration.
///
/// This is an assignment rule, not prevention: no damage event is created, so
/// effects that make damage unpreventable do not override it.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct AssignNoCombatDamageEffect {
    pub source: ChooseSpec,
    pub until: Until,
}

impl AssignNoCombatDamageEffect {
    pub fn new(source: ChooseSpec, until: Until) -> Self {
        Self { source, until }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct PreventAllCombatDamageEffect {
    pub target: CombatDamagePreventionTarget,
    pub until: Until,
    /// Preserve the active-voice oracle surface, "<sources> would deal".
    pub source_would_deal_surface: bool,
}

impl PreventAllCombatDamageEffect {
    pub fn new(target: CombatDamagePreventionTarget, until: Until) -> Self {
        Self {
            target,
            until,
            source_would_deal_surface: false,
        }
    }

    pub fn with_source_would_deal_surface(mut self) -> Self {
        self.source_would_deal_surface = true;
        self
    }
}

/// What a prevention shield protects.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub enum PreventionTarget {
    /// Protects a specific player.
    Player(crate::ids::PlayerId),
    /// Protects a specific permanent.
    Permanent(crate::ids::ObjectId),
    /// Protects all permanents matching a filter.
    PermanentsMatching(ObjectFilter),
    /// Protects the controller and permanents matching a filter.
    YouAndPermanentsMatching(ObjectFilter),
    /// Protects all players.
    Players,
    /// Protects "you" (the shield's controller).
    You,
    /// Protects "you and permanents you control".
    YouAndPermanentsYouControl,
    /// Protects everything.
    All,
}

/// Filter for what kind of damage a prevention shield applies to.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Default, TagKeyWalk)]
pub struct DamageFilter {
    /// Only prevent combat damage.
    pub combat_only: bool,
    /// Only prevent noncombat damage.
    pub noncombat_only: bool,
    /// Only prevent damage from sources matching this filter.
    pub from_source: Option<ObjectFilter>,
    /// Only prevent damage from sources of these colors.
    pub from_colors: Option<Vec<Color>>,
    /// Only prevent damage from sources of these card types.
    pub from_card_types: Option<Vec<CardType>>,
    /// Only prevent damage from a specific source.
    pub from_specific_source: Option<crate::ids::ObjectId>,
    /// Do not prevent damage from this independently chosen source.
    pub excluded_specific_source: Option<crate::ids::ObjectId>,
    /// CR 400.7c: the one permanent this exact spell became. This is populated
    /// only by its Stack -> Battlefield transition, never by stable-card lookup.
    #[cfg_attr(feature = "serde", serde(default))]
    pub resolved_permanent_source: Option<crate::ids::ObjectId>,
    /// Only prevent damage whose causing spell or ability targets the
    /// protected object (Silhouette: "If a spell or ability that targets that
    /// creature would cause a source to deal damage to that creature"). The
    /// damage event's `EventCause::targeted_objects` carries those targets.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "std::ops::Not::not"))]
    pub cause_targets_protected: bool,
}

impl DamageFilter {
    /// Create a filter that matches all damage.
    pub fn all() -> Self {
        Self::default()
    }

    /// Create a filter for combat damage only.
    pub fn combat() -> Self {
        Self {
            combat_only: true,
            ..Default::default()
        }
    }

    /// Create a filter for noncombat damage only.
    pub fn noncombat() -> Self {
        Self {
            noncombat_only: true,
            ..Default::default()
        }
    }

    /// Create a filter for damage from sources of a specific color.
    pub fn from_color(color: Color) -> Self {
        Self {
            from_colors: Some(vec![color]),
            ..Default::default()
        }
    }

    /// Create a filter for damage from a specific source.
    pub fn from_source(source: crate::ids::ObjectId) -> Self {
        Self {
            from_specific_source: Some(source),
            ..Default::default()
        }
    }

    /// Check if this filter matches the given damage parameters.
    pub fn matches(
        &self,
        is_combat: bool,
        source: crate::ids::ObjectId,
        source_colors: &ColorSet,
        source_card_types: &[CardType],
    ) -> bool {
        if self.combat_only && !is_combat {
            return false;
        }
        if self.noncombat_only && is_combat {
            return false;
        }
        if let Some(specific) = self.from_specific_source
            && source != specific
            && self.resolved_permanent_source != Some(source)
        {
            return false;
        }
        if self.excluded_specific_source == Some(source) {
            return false;
        }
        if let Some(ref colors) = self.from_colors {
            let matches_color = colors.iter().any(|c| source_colors.contains(*c));
            if !matches_color {
                return false;
            }
        }
        if let Some(ref types) = self.from_card_types {
            let matches_type = types.iter().any(|t| source_card_types.contains(t));
            if !matches_type {
                return false;
            }
        }
        true
    }
}

/// Effect that prevents all damage until a duration expires.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(bound(deserialize = "E: serde::Deserialize<'de>"))
)]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct PreventAllDamageEffect<E = ()> {
    /// What this shield protects.
    pub target: PreventionTarget,
    /// What kinds of damage this shield prevents.
    pub damage_filter: DamageFilter,
    /// Whether the source is chosen as the effect resolves.
    pub source_of_your_choice: bool,
    /// Whether the chosen source must share a color with mana spent on the
    /// activation that created this prevention effect.
    pub source_choice_shares_activation_mana_color: bool,
    /// An independently targeted source whose damage this shield applies to.
    pub source_target: Option<ChooseSpec>,
    /// An independently targeted source whose damage this shield excludes.
    pub excluded_source_target: Option<ChooseSpec>,
    /// Protect the resolving ability's source object.
    pub protect_source: bool,
    pub until: Until,
    /// Bind an incoming shield to the same selected source(s).
    #[cfg_attr(feature = "serde", serde(default))]
    pub protect_source_target: bool,
    /// Programs executed for the actual amount prevented by this shield.
    #[cfg_attr(feature = "serde", serde(default))]
    pub follow_up_effects: Vec<E>,
    /// Authored "<source> would deal" rather than "that would be dealt by
    /// <source>"; presentation only.
    #[cfg_attr(feature = "serde", serde(default))]
    pub source_would_deal_surface: bool,
}

impl<E> PreventAllDamageEffect<E> {
    /// Create a new prevent-all-damage effect.
    pub fn new(target: PreventionTarget, damage_filter: DamageFilter, until: Until) -> Self {
        Self {
            target,
            damage_filter,
            source_of_your_choice: false,
            source_choice_shares_activation_mana_color: false,
            source_target: None,
            excluded_source_target: None,
            protect_source: false,
            until,
            protect_source_target: false,
            follow_up_effects: Vec::new(),
            source_would_deal_surface: false,
        }
    }

    pub fn with_source_would_deal_surface(mut self) -> Self {
        self.source_would_deal_surface = true;
        self
    }

    pub fn with_follow_up_effects(mut self, effects: Vec<E>) -> Self {
        self.follow_up_effects = effects;
        self
    }

    pub fn try_map_effects<F, Error>(
        self,
        mut map: impl FnMut(E) -> Result<F, Error>,
    ) -> Result<PreventAllDamageEffect<F>, Error> {
        Ok(PreventAllDamageEffect {
            target: self.target,
            damage_filter: self.damage_filter,
            source_of_your_choice: self.source_of_your_choice,
            source_choice_shares_activation_mana_color: self
                .source_choice_shares_activation_mana_color,
            source_target: self.source_target,
            excluded_source_target: self.excluded_source_target,
            protect_source: self.protect_source,
            until: self.until,
            protect_source_target: self.protect_source_target,
            follow_up_effects: self
                .follow_up_effects
                .into_iter()
                .map(&mut map)
                .collect::<Result<Vec<_>, Error>>()?,
            source_would_deal_surface: self.source_would_deal_surface,
        })
    }

    /// Restrict this prevention shield to a source chosen as the effect resolves.
    pub fn with_source_of_your_choice(mut self) -> Self {
        self.source_of_your_choice = true;
        self
    }

    /// Restrict the chosen source to colors represented in this activation's
    /// mana payment.
    pub fn with_source_choice_sharing_activation_mana_color(mut self) -> Self {
        self.source_of_your_choice = true;
        self.source_choice_shares_activation_mana_color = true;
        self
    }

    pub fn with_target_source(mut self, source: ChooseSpec) -> Self {
        self.source_target = Some(source);
        self
    }

    pub fn protecting_target_source(mut self) -> Self {
        self.protect_source_target = true;
        self
    }

    pub fn excluding_target_source(mut self, source: ChooseSpec) -> Self {
        self.excluded_source_target = Some(source);
        self
    }

    pub fn protecting_source(mut self) -> Self {
        self.protect_source = true;
        self
    }

    /// Prevent all damage to everything.
    pub fn all(until: Until) -> Self {
        Self::new(PreventionTarget::All, DamageFilter::all(), until)
    }

    /// Prevent all damage to the controller.
    pub fn to_you(until: Until) -> Self {
        Self::new(PreventionTarget::You, DamageFilter::all(), until)
    }

    /// Prevent all damage to permanents matching the filter.
    pub fn matching(filter: ObjectFilter, until: Until) -> Self {
        Self::new(
            PreventionTarget::PermanentsMatching(filter),
            DamageFilter::all(),
            until,
        )
    }

    /// Prevent all damage to everything with a damage filter.
    pub fn all_with_filter(damage_filter: DamageFilter, until: Until) -> Self {
        Self::new(PreventionTarget::All, damage_filter, until)
    }

    /// Prevent all damage to permanents matching the filter with a damage filter.
    pub fn matching_with_filter(
        filter: ObjectFilter,
        damage_filter: DamageFilter,
        until: Until,
    ) -> Self {
        Self::new(
            PreventionTarget::PermanentsMatching(filter),
            damage_filter,
            until,
        )
    }

    /// Prevent all damage to creatures you control.
    pub fn your_creatures(until: Until) -> Self {
        Self::matching(ObjectFilter::creature().you_control(), until)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct CreateEmblemEffect<E> {
    pub emblem: E,
}

impl<E> CreateEmblemEffect<E> {
    pub fn new(emblem: E) -> Self {
        Self { emblem }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct GrantEffect<G, D> {
    pub grantable: G,
    pub target: ChooseSpec,
    pub duration: D,
}

impl<G, D> GrantEffect<G, D> {
    pub fn new(grantable: G, target: ChooseSpec, duration: D) -> Self {
        Self {
            grantable,
            target,
            duration,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct GrantBySpecEffect<S, D> {
    pub spec: S,
    pub player: PlayerFilter,
    pub duration: D,
}

impl<S, D> GrantBySpecEffect<S, D> {
    pub fn new(spec: S, player: PlayerFilter, duration: D) -> Self {
        Self {
            spec,
            player,
            duration,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ShuffleObjectsIntoLibraryEffect {
    pub target: ChooseSpec,
    pub player: PlayerFilter,
    /// The printed destination explicitly names the affected objects' owners'
    /// libraries (for example, "into its owner's library").
    ///
    /// `player` still carries the executable owner relation. This flag keeps
    /// the destination surface distinct from clauses whose grammatical subject
    /// is the owner, such as "Its owner shuffles it into their library."
    pub owner_library_destination: bool,
    /// Preserve a possessive grammatical subject such as "Target creature's
    /// owner" instead of the equivalent "The owner of target creature."
    pub possessive_owner_subject: bool,
    /// Shuffle the explicit player even when no selected object belongs to them.
    #[cfg_attr(feature = "serde", serde(default))]
    pub shuffle_subject_library: bool,
}

impl ShuffleObjectsIntoLibraryEffect {
    pub fn new(target: ChooseSpec, player: PlayerFilter) -> Self {
        Self {
            target,
            player,
            owner_library_destination: false,
            possessive_owner_subject: false,
            shuffle_subject_library: false,
        }
    }

    pub fn with_owner_library_destination(mut self) -> Self {
        self.owner_library_destination = true;
        self
    }

    pub fn with_possessive_owner_subject(mut self) -> Self {
        self.possessive_owner_subject = true;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ExchangeTextBoxesEffect {
    pub target: ChooseSpec,
    /// Exchange the source with the single selected object. Otherwise select two objects.
    #[cfg_attr(feature = "serde", serde(default))]
    pub include_source: bool,
    #[cfg_attr(
        feature = "serde",
        serde(default = "exchange_text_box_default_duration")
    )]
    pub duration: crate::effect::Until,
}

fn exchange_text_box_default_duration() -> crate::effect::Until {
    crate::effect::Until::ThisLeavesTheBattlefield
}

impl ExchangeTextBoxesEffect {
    pub fn new(target: ChooseSpec) -> Self {
        Self {
            target,
            include_source: false,
            duration: exchange_text_box_default_duration(),
        }
    }

    pub fn with_source(mut self) -> Self {
        self.include_source = true;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct EnergyCountersEffect {
    pub count: Value,
    pub player: PlayerFilter,
}

impl EnergyCountersEffect {
    pub fn new(count: impl Into<Value>, player: PlayerFilter) -> Self {
        Self {
            count: count.into(),
            player,
        }
    }

    pub fn you(count: impl Into<Value>) -> Self {
        Self::new(count, PlayerFilter::You)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ExperienceCountersEffect {
    pub count: Value,
    pub player: PlayerFilter,
}

impl ExperienceCountersEffect {
    pub fn new(count: impl Into<Value>, player: PlayerFilter) -> Self {
        Self {
            count: count.into(),
            player,
        }
    }

    pub fn you(count: impl Into<Value>) -> Self {
        Self::new(count, PlayerFilter::You)
    }
}

/// A player gets counters of a typed kind that has no dedicated effect
/// (rad counters, CR 122.1i).
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct GivePlayerCountersEffect {
    pub counter_type: CounterType,
    pub count: Value,
    pub player: PlayerFilter,
}

impl GivePlayerCountersEffect {
    pub fn new(counter_type: CounterType, count: impl Into<Value>, player: PlayerFilter) -> Self {
        Self {
            counter_type,
            count: count.into(),
            player,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct TicketCountersEffect {
    pub count: Value,
    pub player: PlayerFilter,
}

impl TicketCountersEffect {
    pub fn new(count: impl Into<Value>, player: PlayerFilter) -> Self {
        Self {
            count: count.into(),
            player,
        }
    }

    pub fn you(count: impl Into<Value>) -> Self {
        Self::new(count, PlayerFilter::You)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct DiscoverEffect {
    pub count: Value,
    pub player: PlayerFilter,
}

impl DiscoverEffect {
    pub fn new(count: impl Into<Value>, player: PlayerFilter) -> Self {
        Self {
            count: count.into(),
            player,
        }
    }

    pub fn you(count: impl Into<Value>) -> Self {
        Self::new(count, PlayerFilter::You)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct SetBasePowerToughnessEffect {
    pub target: ChooseSpec,
    pub power: Value,
    pub toughness: Value,
    pub duration: Until,
}

impl SetBasePowerToughnessEffect {
    pub fn new(
        target: ChooseSpec,
        power: impl Into<Value>,
        toughness: impl Into<Value>,
        duration: Until,
    ) -> Self {
        Self {
            target,
            power: power.into(),
            toughness: toughness.into(),
            duration,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Default, TagKeyWalk, Hash)]
pub enum RestrictionStart {
    #[default]
    Immediate,
    NextTurn(PlayerFilter),
    /// Only during the combat created by the preceding additional-phase effect.
    LastAddedCombatPhase,
    /// During the exact extra turn created earlier in this resolution.
    CreatedExtraTurn,
}

/// Authored placement of a temporary restriction's duration.
///
/// This affects compiled text only; runtime expiration is still governed by
/// `CantEffect::duration`.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub enum RestrictionDurationSurface {
    #[default]
    Default,
    LeadingUntilEndOfTurn,
    LeadingUntilYourNextTurn,
    /// "during its controller's next two untap steps" (Telekinesis): a
    /// next-untap-step duration covering this many of that player's untap
    /// steps. Unlike the other surfaces this one is executable: the
    /// restriction survives the first `count - 1` of those steps.
    NextUntapSteps(u32),
    /// "This turn and next turn, ..." (Peace Talks): an end-of-turn duration
    /// that spans through the end of the next turn (CR 611.2a). The engine
    /// extends the restriction's end-of-turn expiry by one turn. Appended.
    ThisTurnAndNextTurn,
}

impl RestrictionDurationSurface {
    /// Further untap steps a next-untap-step restriction still covers after
    /// the first one.
    pub fn additional_untap_steps(self) -> u32 {
        match self {
            Self::NextUntapSteps(count) => count.saturating_sub(1),
            _ => 0,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct CantEffect {
    pub restriction: Restriction,
    pub duration: Until,
    pub start: RestrictionStart,
    pub duration_surface: RestrictionDurationSurface,
}

impl CantEffect {
    pub fn new(restriction: Restriction, duration: Until) -> Self {
        Self {
            restriction,
            duration,
            start: RestrictionStart::Immediate,
            duration_surface: RestrictionDurationSurface::Default,
        }
    }

    pub fn starting(restriction: Restriction, duration: Until, start: RestrictionStart) -> Self {
        Self {
            restriction,
            duration,
            start,
            duration_surface: RestrictionDurationSurface::Default,
        }
    }

    pub fn with_duration_surface(mut self, surface: RestrictionDurationSurface) -> Self {
        self.duration_surface = surface;
        self
    }

    pub fn until_end_of_turn(restriction: Restriction) -> Self {
        Self::new(restriction, Until::EndOfTurn)
    }

    pub fn during_next_turn(restriction: Restriction, player: PlayerFilter) -> Self {
        Self::starting(
            restriction,
            Until::EndOfTurn,
            RestrictionStart::NextTurn(player),
        )
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ModifyPowerToughnessForEachEffect {
    pub target: ChooseSpec,
    pub power_per: i32,
    pub toughness_per: i32,
    pub count: Value,
    pub duration: Until,
}

impl ModifyPowerToughnessForEachEffect {
    pub fn new(
        target: ChooseSpec,
        power_per: i32,
        toughness_per: i32,
        count: Value,
        duration: Until,
    ) -> Self {
        Self {
            target,
            power_per,
            toughness_per,
            count,
            duration,
        }
    }

    pub fn symmetric(target: ChooseSpec, per: i32, count: Value, duration: Until) -> Self {
        Self::new(target, per, per, count, duration)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct RemoveUpToAnyCountersEffect {
    pub max_count: Value,
    pub target: ChooseSpec,
    /// Whether removing fewer than the available maximum is allowed.
    pub up_to: bool,
}

impl RemoveUpToAnyCountersEffect {
    pub fn new(max_count: impl Into<Value>, target: ChooseSpec) -> Self {
        Self {
            max_count: max_count.into(),
            target,
            up_to: true,
        }
    }

    pub fn exact(max_count: impl Into<Value>, target: ChooseSpec) -> Self {
        Self {
            max_count: max_count.into(),
            target,
            up_to: false,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct RemoveUpToCountersEffect {
    pub counter_type: crate::counter::CounterType,
    pub max_count: Value,
    pub target: ChooseSpec,
}

impl RemoveUpToCountersEffect {
    pub fn new(
        counter_type: crate::counter::CounterType,
        max_count: impl Into<Value>,
        target: ChooseSpec,
    ) -> Self {
        Self {
            counter_type,
            max_count: max_count.into(),
            target,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct AttachToEffect {
    pub target: ChooseSpec,
}

impl AttachToEffect {
    pub fn new(target: ChooseSpec) -> Self {
        Self { target }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ReconfigureEffect {
    pub target: ChooseSpec,
}

impl ReconfigureEffect {
    pub fn new(target: ChooseSpec) -> Self {
        Self { target }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct AttachObjectsEffect {
    pub objects: ChooseSpec,
    pub target: ChooseSpec,
    /// Choose a legal destination separately for each object being attached.
    ///
    /// This models plural-destination instructions such as "return any
    /// number of Aura cards ... attached to creatures you control." A single
    /// destination remains the default for ordinary attach instructions.
    pub individual_targets: bool,
}

impl AttachObjectsEffect {
    pub fn new(objects: ChooseSpec, target: ChooseSpec) -> Self {
        Self {
            objects,
            target,
            individual_targets: false,
        }
    }

    pub fn with_individual_targets(mut self) -> Self {
        self.individual_targets = true;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct UnattachObjectsEffect {
    pub objects: ChooseSpec,
}

impl UnattachObjectsEffect {
    pub fn new(objects: ChooseSpec) -> Self {
        Self { objects }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct RevealTopEffect {
    pub player: PlayerFilter,
    pub tag: Option<TagKey>,
}

impl RevealTopEffect {
    pub fn new(player: PlayerFilter, tag: Option<TagKey>) -> Self {
        Self { player, tag }
    }

    pub fn tagged(player: PlayerFilter, tag: impl Into<TagKey>) -> Self {
        Self::new(player, Some(tag.into()))
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ReturnAsAuraOptions {
    pub attachment_filter: ObjectFilter,
    pub remove_all_abilities: bool,
}

impl ReturnAsAuraOptions {
    pub fn new(attachment_filter: ObjectFilter) -> Self {
        Self {
            attachment_filter,
            remove_all_abilities: false,
        }
    }

    pub fn remove_all_abilities(mut self) -> Self {
        self.remove_all_abilities = true;
        self
    }
}

/// Return the resolving ability's source from either its owner's graveyard or
/// exile to the battlefield. This is intentionally source-only: the two-zone
/// origin is what makes the ability functional outside the battlefield.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ReturnFromGraveyardOrExileToBattlefieldEffect {
    pub tapped: bool,
    #[cfg_attr(feature = "serde", serde(default))]
    pub returning_player: Option<PlayerFilter>,
}

impl ReturnFromGraveyardOrExileToBattlefieldEffect {
    pub fn new(tapped: bool) -> Self {
        Self { tapped, returning_player: None }
    }

    pub fn under_control_of(mut self, player: PlayerFilter) -> Self {
        self.returning_player = Some(player);
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ReturnFromGraveyardToHandEffect {
    pub target: ChooseSpec,
    pub random: bool,
    /// Player explicitly presented as performing the return action. Runtime
    /// movement remains object-based; this preserves causative clauses such
    /// as "you may have that player return ...".
    pub actor_surface: Option<PlayerFilter>,
    /// Contextual graveyard owner named by the oracle origin. Runtime movement
    /// continues to use object ownership; this is presentation-only.
    pub graveyard_player_surface: Option<PlayerFilter>,
    /// Contextual player named by the oracle destination. Runtime movement
    /// remains owner-based; this field is presentation-only.
    pub destination_player_surface: Option<PlayerFilter>,
}

impl ReturnFromGraveyardToHandEffect {
    pub fn new(target: ChooseSpec, random: bool) -> Self {
        Self {
            target,
            random,
            actor_surface: None,
            graveyard_player_surface: None,
            destination_player_surface: None,
        }
    }

    pub fn with_actor_surface(mut self, player: PlayerFilter) -> Self {
        self.actor_surface = Some(player);
        self
    }

    pub fn with_graveyard_player_surface(mut self, player: PlayerFilter) -> Self {
        self.graveyard_player_surface = Some(player);
        self
    }

    pub fn with_destination_player_surface(mut self, player: PlayerFilter) -> Self {
        self.destination_player_surface = Some(player);
        self
    }

    pub fn any_card() -> Self {
        Self::new(
            ChooseSpec::card_in_zone(crate::zone::Zone::Graveyard),
            false,
        )
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct PutOntoBattlefieldEffect {
    pub target: ChooseSpec,
    pub tapped: bool,
    pub controller: PlayerFilter,
    /// Counters that are part of this object's battlefield-entry event.
    pub enters_with_counters: Vec<BattlefieldEntryCounterSpec>,
}

impl PutOntoBattlefieldEffect {
    pub fn new(target: ChooseSpec, tapped: bool, controller: PlayerFilter) -> Self {
        Self {
            target,
            tapped,
            controller,
            enters_with_counters: Vec::new(),
        }
    }

    pub fn with_entry_counter(mut self, counter: BattlefieldEntryCounterSpec) -> Self {
        self.enters_with_counters.push(counter);
        self
    }

    pub fn you_control(target: ChooseSpec, tapped: bool) -> Self {
        Self::new(target, tapped, PlayerFilter::You)
    }

    pub fn owner_control(target: ChooseSpec, tapped: bool) -> Self {
        Self::new(target, tapped, PlayerFilter::OwnerOf(ObjectRef::Target))
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ShuffleLibraryEffect {
    pub player: PlayerFilter,
    pub target_spec: Option<ChooseSpec>,
}

impl ShuffleLibraryEffect {
    pub fn new(player: PlayerFilter) -> Self {
        let target_spec = match &player {
            PlayerFilter::Target(inner) => {
                Some(ChooseSpec::target(ChooseSpec::Player((**inner).clone())))
            }
            _ => None,
        };
        Self {
            player,
            target_spec,
        }
    }

    pub fn you() -> Self {
        Self::new(PlayerFilter::You)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct MayMoveToZoneEffect {
    pub target: ChooseSpec,
    pub zone: crate::zone::Zone,
    pub decider: PlayerFilter,
}

impl MayMoveToZoneEffect {
    pub fn new(target: ChooseSpec, zone: crate::zone::Zone, decider: PlayerFilter) -> Self {
        Self {
            target,
            zone,
            decider,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct LookAtTopCardsEffect {
    /// The player whose library supplies the cards.
    pub player: PlayerFilter,
    /// The player who is allowed to see the cards. Public reveals ignore this
    /// field and remain visible to every player.
    pub viewer: PlayerFilter,
    pub count: Value,
    pub tag: TagKey,
    pub reveal: bool,
}

impl LookAtTopCardsEffect {
    pub fn new(player: PlayerFilter, count: impl Into<Value>, tag: impl Into<TagKey>) -> Self {
        Self {
            player,
            viewer: PlayerFilter::You,
            count: count.into(),
            tag: tag.into(),
            reveal: false,
        }
    }

    pub fn revealing(
        player: PlayerFilter,
        count: impl Into<Value>,
        tag: impl Into<TagKey>,
    ) -> Self {
        Self {
            player,
            viewer: PlayerFilter::You,
            count: count.into(),
            tag: tag.into(),
            reveal: true,
        }
    }

    pub fn viewed_by(mut self, viewer: PlayerFilter) -> Self {
        self.viewer = viewer;
        self
    }
}

/// Look at the top `count` cards of a planar deck and choose exactly one of
/// them to move to that planar deck's bottom. The other cards keep their
/// relative order on top.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ReorderTopPlanarDeckEffect {
    pub player: PlayerFilter,
    pub chooser: PlayerFilter,
    pub count: u32,
}

impl ReorderTopPlanarDeckEffect {
    pub fn new(player: PlayerFilter, chooser: PlayerFilter, count: u32) -> Self {
        Self {
            player,
            chooser,
            count,
        }
    }

    pub fn you(count: u32) -> Self {
        Self::new(PlayerFilter::You, PlayerFilter::You, count)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct MonstrosityEffect {
    pub n: Value,
    #[cfg_attr(feature = "serde", serde(default))]
    pub descriptive: bool,
}

impl MonstrosityEffect {
    pub fn counters_then_become_monstrous(n: impl Into<Value>) -> Self {
        Self { n: n.into(), descriptive: true }
    }
    pub fn new(n: impl Into<Value>) -> Self {
        Self { n: n.into(), descriptive: false }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub struct EvolveEffect;

impl EvolveEffect {
    pub const fn new() -> Self {
        Self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub struct SoulbondPairEffect {
    #[cfg_attr(feature = "serde", serde(default))]
    pub descriptive: bool,
}

impl SoulbondPairEffect {
    pub const fn new() -> Self {
        Self { descriptive: false }
    }
}

/// Remove one still-present group from a compiler-owned typed text plan.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct RemoveOptionalTextFragmentEffect { pub target: ChooseSpec, pub until: Until }
/// Establish one directed named relationship from a source to a permanent.
/// New relationships of the same name replace that source's prior target;
/// different sources may share a target. Both ends retain their controller.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct LinkPermanentsEffect {
    pub source: ChooseSpec,
    pub target: ChooseSpec,
    pub relation: String,
    pub require_creatures: bool,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct TransformEffect {
    pub target: ChooseSpec,
}

impl TransformEffect {
    pub fn new(target: ChooseSpec) -> Self {
        Self { target }
    }

    pub fn source() -> Self {
        Self::new(ChooseSpec::Source)
    }

    pub fn target_permanent() -> Self {
        Self::new(ChooseSpec::target(ChooseSpec::permanent()))
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum CopyInstructionSurface {
    /// `Copy it. You may cast the copy.`
    SeparateIt,
    /// `Copy that card. You may cast the copy.`
    SeparateThatCard,
    /// `Copy it, then you may cast the copy.`
    SeparateItThen,
    /// `Copy it, then you may cast the copy. (A copy of a permanent spell
    /// becomes a token.)`
    SeparateItThenPermanentCopyReminder,
    /// `You may create a copy of <named card>. You may cast the copy.`: an
    /// authored optional creation ahead of the optional cast. Creating a copy
    /// that is never cast has no observable result, so it executes as the one
    /// optional cast.
    OptionalCreate,
    /// `Copy them. You may cast any number of the copies.`: one optional
    /// copy-cast per card of a just-produced set, authored as a plural copy
    /// instruction rather than a per-card loop sentence.
    AnyNumberOfCopies,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, TagKeyWalk)]
#[cfg_attr(feature = "serde", serde(bound(deserialize = "C: serde::Deserialize<'de>")))]
pub struct CastTaggedEffect<C> {
    /// Copy the printed definition identified by the retained name, not the current object.
    #[cfg_attr(feature = "serde", serde(default))]
    pub copy_named_definition: bool,
    pub tag: TagKey,
    pub player: PlayerFilter,
    pub allow_land: bool,
    pub as_copy: bool,
    /// The authored cast-copy instruction carried the standard reminder that
    /// ordinary costs are still paid and permanent-spell copies become
    /// tokens. This is presentation metadata; `as_copy` owns the executable
    /// semantics.
    pub copy_cast_reminder_surface: bool,
    /// The authored copy instruction was separate from the exile action.
    /// This is presentation-only; `as_copy` owns the executable semantics.
    pub copy_instruction_surface: Option<CopyInstructionSurface>,
    pub without_paying_mana_cost: bool,
    /// A mandatory mana cost imposed by the resolving instruction in
    /// addition to the spell's ordinary costs.
    pub additional_mana_cost: Option<ManaCost>,
    pub cost_reduction: Option<ManaCost>,
    pub mana_spend_mode: crate::value_model::ManaSpendMode,
    /// A non-mana payment made rather than paying the spell's mana cost
    /// ("by paying an amount of {E} equal to its mana value rather than
    /// paying its mana cost").
    #[cfg_attr(feature = "serde", serde(default))]
    pub alternative_payment: Option<CastTaggedAlternativePayment>,
    /// The resolving instruction's mandatory alternative to the mana cost.
    /// Other additional costs still apply. None preserves the ordinary price.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub alternative_cost: Option<crate::TotalCost<C>>,
    /// A captured named replacement price. A later grant/index change cannot
    /// change either the paid name or the complete retained cost.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub alternative_cost_label: Option<String>,
    /// While casting, the caster may activate only mana abilities of lands
    /// they control, and that mana funds only this spell or other such land
    /// mana abilities (Word of Command).
    #[cfg_attr(feature = "serde", serde(default))]
    pub caster_land_mana_abilities_only: bool,
    /// When the caster is not the instruction's controller, the controller
    /// controls the caster while the cast spell resolves (CR 722).
    #[cfg_attr(feature = "serde", serde(default))]
    pub control_caster_while_spell_resolves: bool,
    /// The printed instruction names the zone the card is cast from ("you
    /// may cast it from your graveyard", Oskar, Rubbish Reclaimer). The cast
    /// is offered only while the tagged card is still in that zone; a card a
    /// replacement put elsewhere (a discard redirected to exile) isn't cast.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub required_zone: Option<crate::zone::Zone>,
    /// CR 601.3e: the instruction permits casting only a spell with these
    /// characteristics ("cast an instant or sorcery spell with mana value 3
    /// or less", "if the spell's mana value is ..."). The proposed spell (the
    /// face being cast, as it would exist on the stack) must match, or the
    /// proposal is reversed.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub required_spell: Option<crate::filter_model::ObjectFilter>,
}

/// A payment the resolving instruction substitutes for the cast spell's mana
/// cost.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum CastTaggedAlternativePayment {
    /// Pay energy equal to the spell's mana value.
    EnergyEqualToManaValue,
}

impl<C: PartialEq> PartialEq for CastTaggedEffect<C> {
    fn eq(&self, other: &Self) -> bool {
        self.tag == other.tag
            && self.copy_named_definition == other.copy_named_definition
            && self.player == other.player
            && self.allow_land == other.allow_land
            && self.as_copy == other.as_copy
            && self.without_paying_mana_cost == other.without_paying_mana_cost
            && self.additional_mana_cost == other.additional_mana_cost
            && self.cost_reduction == other.cost_reduction
            && self.mana_spend_mode == other.mana_spend_mode
            && self.alternative_payment == other.alternative_payment
            && self.alternative_cost == other.alternative_cost
            && self.alternative_cost_label == other.alternative_cost_label
            && self.caster_land_mana_abilities_only == other.caster_land_mana_abilities_only
            && self.control_caster_while_spell_resolves
                == other.control_caster_while_spell_resolves
            && self.required_zone == other.required_zone
            && self.required_spell == other.required_spell
    }
}

impl<C> CastTaggedEffect<C> {
    pub fn new(tag: impl Into<TagKey>, player: PlayerFilter) -> Self {
        Self {
            copy_named_definition: false,
            tag: tag.into(),
            player,
            allow_land: false,
            as_copy: false,
            copy_cast_reminder_surface: false,
            copy_instruction_surface: None,
            without_paying_mana_cost: false,
            additional_mana_cost: None,
            cost_reduction: None,
            mana_spend_mode: crate::value_model::ManaSpendMode::Normal,
            alternative_payment: None,
            alternative_cost: None,
            alternative_cost_label: None,
            caster_land_mana_abilities_only: false,
            control_caster_while_spell_resolves: false,
            required_zone: None,
            required_spell: None,
        }
    }

    pub fn from_zone(mut self, zone: crate::zone::Zone) -> Self {
        self.required_zone = Some(zone);
        self
    }

    pub fn caster_land_mana_abilities_only(mut self) -> Self {
        self.caster_land_mana_abilities_only = true;
        self
    }

    pub fn control_caster_while_spell_resolves(mut self) -> Self {
        self.control_caster_while_spell_resolves = true;
        self
    }

    pub fn with_alternative_cost(mut self, cost: crate::TotalCost<C>) -> Self {
        self.alternative_cost = Some(cost);
        self
    }

    pub fn try_map_cost<C2, Error>(self, mut map: impl FnMut(C) -> Result<C2, Error>) -> Result<CastTaggedEffect<C2>, Error> {
        Ok(CastTaggedEffect {
            copy_named_definition: self.copy_named_definition,
            tag: self.tag, player: self.player, allow_land: self.allow_land, as_copy: self.as_copy,
            copy_cast_reminder_surface: self.copy_cast_reminder_surface,
            copy_instruction_surface: self.copy_instruction_surface,
            without_paying_mana_cost: self.without_paying_mana_cost,
            additional_mana_cost: self.additional_mana_cost, cost_reduction: self.cost_reduction,
            mana_spend_mode: self.mana_spend_mode, alternative_payment: self.alternative_payment,
            alternative_cost: self.alternative_cost.map(|cost| cost.try_map(&mut map)).transpose()?,
            alternative_cost_label: self.alternative_cost_label,
            caster_land_mana_abilities_only: self.caster_land_mana_abilities_only,
            control_caster_while_spell_resolves: self.control_caster_while_spell_resolves,
            required_zone: self.required_zone,
            required_spell: self.required_spell,
        })
    }

    pub fn alternative_payment(mut self, payment: CastTaggedAlternativePayment) -> Self {
        self.alternative_payment = Some(payment);
        self
    }

    pub fn allow_land(mut self) -> Self {
        self.allow_land = true;
        self
    }

    pub fn as_copy(mut self) -> Self {
        self.as_copy = true;
        self
    }

    pub fn with_copy_cast_reminder_surface(mut self) -> Self {
        self.copy_cast_reminder_surface = true;
        self
    }

    pub fn with_separate_copy_instruction_surface(mut self) -> Self {
        self.copy_instruction_surface = Some(CopyInstructionSurface::SeparateThatCard);
        self
    }

    pub fn without_paying_mana_cost(mut self) -> Self {
        self.without_paying_mana_cost = true;
        self
    }

    pub fn additional_mana_cost(mut self, cost: ManaCost) -> Self {
        self.additional_mana_cost = Some(cost);
        self
    }

    pub fn cost_reduction(mut self, reduction: ManaCost) -> Self {
        self.cost_reduction = Some(reduction);
        self
    }

    pub fn mana_spend_mode(mut self, mode: crate::value_model::ManaSpendMode) -> Self {
        self.mana_spend_mode = mode;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum LibraryBottomOrder {
    Random,
    ChooserChooses,
}

/// Authored surface for disposing of the exact complement of a tagged
/// looked/revealed collection. Execution is identical for both variants, but
/// retaining the surface lets compiled text distinguish a terse "the rest"
/// instruction from an explicit revealed-card complement.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum LibraryRemainderSurface {
    Rest,
    /// Authored bare "the rest" ("then put the rest on the bottom of your
    /// library in a random order").
    RestBare,
    /// A new authored sentence beginning "Then put the rest ...".
    SentenceLeadingThenRest,
    /// "the rest of the cards revealed this way"
    RestOfCardsRevealedThisWay,
    /// "the cards you revealed this way"
    CardsYouRevealedThisWay,
    RevealedCardsNotPutOntoBattlefield,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum LibraryConsultMode {
    Reveal,
    Exile,
    /// "<player> mills a card, then repeats this process until ..." (Helm
    /// of Obedience): each step is an ordinary one-card mill; the cards put
    /// into a graveyard this way are the consulted cards (CR 701.13a).
    Mill,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct PutTaggedRemainderOnLibraryBottomEffect {
    pub tag: TagKey,
    pub keep_tagged: Option<TagKey>,
    pub order: LibraryBottomOrder,
    pub player: PlayerFilter,
    pub surface: LibraryRemainderSurface,
}

impl PutTaggedRemainderOnLibraryBottomEffect {
    pub fn new(
        tag: impl Into<TagKey>,
        keep_tagged: Option<TagKey>,
        order: LibraryBottomOrder,
        player: PlayerFilter,
    ) -> Self {
        Self {
            tag: tag.into(),
            keep_tagged,
            order,
            player,
            surface: LibraryRemainderSurface::Rest,
        }
    }

    pub fn with_surface(mut self, surface: LibraryRemainderSurface) -> Self {
        self.surface = surface;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct RemoveAnyCountersAmongEffect {
    pub count: u32,
    pub min_count: u32,
    pub dynamic_count: bool,
    pub display_x: bool,
    /// All counters paid by this effect must come from one chosen object.
    ///
    /// This preserves the distinction between "from a permanent" and
    /// "from among permanents", which have different payment semantics.
    pub single_object: bool,
    pub filter: ObjectFilter,
    pub counter_type: Option<crate::counter::CounterType>,
}

impl RemoveAnyCountersAmongEffect {
    pub fn new(count: u32, filter: ObjectFilter) -> Self {
        Self {
            count,
            min_count: count,
            dynamic_count: false,
            display_x: false,
            single_object: false,
            filter,
            counter_type: None,
        }
    }

    pub fn dynamic(min_count: u32, max_count: u32, filter: ObjectFilter, display_x: bool) -> Self {
        Self {
            count: max_count,
            min_count,
            dynamic_count: true,
            display_x,
            single_object: false,
            filter,
            counter_type: None,
        }
    }

    pub fn with_counter_type(mut self, counter_type: Option<crate::counter::CounterType>) -> Self {
        self.counter_type = counter_type;
        self
    }

    pub fn from_single_object(mut self) -> Self {
        self.single_object = true;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct SacrificePlayerEffect {
    pub filter: ObjectFilter,
    pub count: Value,
    pub player: PlayerFilter,
}

impl SacrificePlayerEffect {
    pub fn new(filter: ObjectFilter, count: impl Into<Value>, player: PlayerFilter) -> Self {
        Self {
            filter,
            count: count.into(),
            player,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct RearrangeLookedCardsInLibraryEffect {
    pub tag: TagKey,
    pub chooser: PlayerFilter,
    pub count: ChoiceCount,
}

impl RearrangeLookedCardsInLibraryEffect {
    pub fn new(tag: impl Into<TagKey>, chooser: PlayerFilter, count: ChoiceCount) -> Self {
        Self {
            tag: tag.into(),
            chooser,
            count,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ChooseNewTargetsEffect {
    pub from_effect: EffectId,
    pub may: bool,
    pub chooser: Option<PlayerFilter>,
    /// Preserve oracle's singular "a new target" surface when the copied
    /// spell has one target. Runtime legality still comes from the copied
    /// stack object's target requirements.
    pub single_target_surface: bool,
}

impl ChooseNewTargetsEffect {
    pub fn new(from_effect: EffectId, may: bool) -> Self {
        Self {
            from_effect,
            may,
            chooser: None,
            single_target_surface: false,
        }
    }

    pub fn new_for_player(from_effect: EffectId, may: bool, chooser: PlayerFilter) -> Self {
        Self {
            from_effect,
            may,
            chooser: Some(chooser),
            single_target_surface: false,
        }
    }

    pub fn with_single_target_surface(mut self) -> Self {
        self.single_target_surface = true;
        self
    }

    pub fn may(from_effect: EffectId) -> Self {
        Self::new(from_effect, true)
    }

    pub fn may_for_player(from_effect: EffectId, chooser: PlayerFilter) -> Self {
        Self::new_for_player(from_effect, true, chooser)
    }

    pub fn must(from_effect: EffectId) -> Self {
        Self::new(from_effect, false)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ExileInsteadOfGraveyardEffect {
    pub player: PlayerFilter,
}

impl ExileInsteadOfGraveyardEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }

    pub fn you() -> Self {
        Self::new(PlayerFilter::You)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ConsultTopOfLibraryEffect {
    #[cfg_attr(feature = "serde", serde(default))]
    pub accumulated_match_tag: Option<TagKey>,
    pub player: PlayerFilter,
    pub mode: LibraryConsultMode,
    pub filter: ObjectFilter,
    pub stop_rule: ConsultTopOfLibraryStopRule,
    /// Optional cap on the total number of exposed cards. This combines with
    /// `FirstMatch` for "a matching card or N cards, whichever comes first."
    pub max_exposed: Option<Value>,
    pub all_tag: TagKey,
    pub match_tag: TagKey,
}

impl ConsultTopOfLibraryEffect {
    pub fn new(
        player: PlayerFilter,
        mode: LibraryConsultMode,
        filter: ObjectFilter,
        stop_rule: ConsultTopOfLibraryStopRule,
        all_tag: impl Into<TagKey>,
        match_tag: impl Into<TagKey>,
    ) -> Self {
        Self {
            accumulated_match_tag: None,
            player,
            mode,
            filter,
            stop_rule,
            max_exposed: None,
            all_tag: all_tag.into(),
            match_tag: match_tag.into(),
        }
    }

    pub fn with_max_exposed(mut self, max_exposed: impl Into<Value>) -> Self {
        self.max_exposed = Some(max_exposed.into());
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct RepeatProcessEffect<E> {
    pub effects: Vec<E>,
    pub condition: EffectId,
    pub predicate: EffectPredicate,
    /// Choices whose earlier rounds the process accumulates ("repeat this
    /// process except that opponent can't choose a card already chosen").
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Vec::is_empty"))]
    pub choice_history: Vec<RepeatProcessChoiceHistory>,
    /// The most times the process is performed ("you may pay {G} up to
    /// three times"); `None` repeats while the continuation holds.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub max_iterations: Option<u32>,
}

/// One choice accumulated across the rounds of a repeated process.
///
/// Before each later round the process moves the objects tagged `chosen` by
/// the round that just finished into `previously_chosen`, and clears
/// `chosen`. A round's choice can then exclude `previously_chosen`, while
/// `chosen` keeps naming only the latest round's choice ("the last chosen
/// card").
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, TagKeyWalk)]
pub struct RepeatProcessChoiceHistory {
    pub chosen: crate::tag::TagKey,
    pub previously_chosen: crate::tag::TagKey,
}

impl RepeatProcessChoiceHistory {
    pub fn new(
        chosen: impl Into<crate::tag::TagKey>,
        previously_chosen: impl Into<crate::tag::TagKey>,
    ) -> Self {
        Self {
            chosen: chosen.into(),
            previously_chosen: previously_chosen.into(),
        }
    }
}

/// "You may pay [cost] to end this effect." (Licids): offers the player a
/// one-shot special action (CR 116.2c) that ends the continuous
/// effects this resolution created so far.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct GrantEndThisEffectPaymentEffect {
    pub player: PlayerFilter,
    pub cost: ManaCost,
}

impl GrantEndThisEffectPaymentEffect {
    pub fn new(player: PlayerFilter, cost: ManaCost) -> Self {
        Self { player, cost }
    }
}

/// Grants a repeatable mana-payment special action through end of turn.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct GrantRepeatableManaPaymentActionUntilEndOfTurnEffect<E> {
    pub player: PlayerFilter,
    pub cost: ManaCost,
    pub effects: Vec<E>,
}

impl<E> GrantRepeatableManaPaymentActionUntilEndOfTurnEffect<E> {
    pub fn new(player: PlayerFilter, cost: ManaCost, effects: Vec<E>) -> Self {
        Self {
            player,
            cost,
            effects,
        }
    }
}

impl<E> RepeatProcessEffect<E> {
    pub fn new(effects: Vec<E>, condition: EffectId, predicate: EffectPredicate) -> Self {
        Self {
            effects,
            condition,
            predicate,
            choice_history: Vec::new(),
            max_iterations: None,
        }
    }

    pub fn with_choice_history(mut self, choice_history: Vec<RepeatProcessChoiceHistory>) -> Self {
        self.choice_history = choice_history;
        self
    }

    pub fn with_max_iterations(mut self, max_iterations: Option<u32>) -> Self {
        self.max_iterations = max_iterations;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct RepeatEffectsEffect<E> {
    pub count: Value,
    pub effects: Vec<E>,
}

impl<E> RepeatEffectsEffect<E> {
    pub fn new(count: impl Into<Value>, effects: Vec<E>) -> Self {
        Self {
            count: count.into(),
            effects,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum LifeBidStart {
    Fixed(u32),
    /// "You start the bidding with a bid of any number" (Pain's Reward).
    ControllerChooses,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct BidLifeEffect<E> {
    /// The auctioned object; `None` for an untargeted auction.
    pub target: Option<ChooseSpec>,
    pub starting_bid: LifeBidStart,
    pub winner_effects: Vec<E>,
    /// "You and target spell's controller bid life" (Mages' Contest): the
    /// only other bidder. `None` means every player bids.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub opponent: Option<PlayerFilter>,
    /// "If you win the bidding, ..." (Mages' Contest): the winner effects
    /// run only when the controller is the high bidder.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "std::ops::Not::not")
    )]
    pub controller_must_win: bool,
}

impl<E> BidLifeEffect<E> {
    pub fn new(target: ChooseSpec, starting_bid: LifeBidStart, winner_effects: Vec<E>) -> Self {
        Self {
            target: Some(target),
            starting_bid,
            winner_effects,
            opponent: None,
            controller_must_win: false,
        }
    }

    pub fn untargeted(starting_bid: LifeBidStart, winner_effects: Vec<E>) -> Self {
        Self {
            target: None,
            starting_bid,
            winner_effects,
            opponent: None,
            controller_must_win: false,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct LoseLifeEffect {
    pub amount: Value,
    pub player: PlayerFilter,
}

impl LoseLifeEffect {
    pub fn new(amount: Value, player: PlayerFilter) -> Self {
        Self { amount, player }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum RepeatProcessPromptKind {
    MayRepeatAnyNumberOfTimes,
}

impl RepeatProcessPromptKind {
    pub fn prompt_text(self) -> &'static str {
        match self {
            Self::MayRepeatAnyNumberOfTimes => "You may repeat this process any number of times",
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct RepeatProcessPromptEffect {
    pub kind: RepeatProcessPromptKind,
    /// None retains the original iterated-player/controller choice owner.
    #[cfg_attr(feature = "serde", serde(default))]
    pub decider: Option<PlayerFilter>,
}

impl RepeatProcessPromptEffect {
    pub fn new(kind: RepeatProcessPromptKind) -> Self {
        Self { kind, decider: None }
    }

    pub fn with_decider(mut self, decider: Option<PlayerFilter>) -> Self {
        self.decider = decider;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ChoosePlayerEffect {
    pub chooser: PlayerFilter,
    pub filter: PlayerFilter,
    pub tag: crate::tag::TagKey,
    pub excluded_tags: Vec<crate::tag::TagKey>,
    pub random: bool,
    pub remember_as_chosen_player: bool,
    /// "For each of those permanents, choose a different opponent." (Dack
    /// Fayden, Helping Hand): every player this effect chooses is also
    /// appended to this tag, and players already in it can't be chosen, so
    /// each iteration of an enclosing loop chooses a different player.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub accumulate_into: Option<crate::tag::TagKey>,
    /// "secretly choose an opponent" (Stalking Leonin): a remembered choice is stored as the chooser's secret for
    /// the source and becomes the source's public chosen player only when a
    /// [`RevealChosenPlayerEffect`] cost reveals it.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "std::ops::Not::not"))]
    pub secretly: bool,
}

impl ChoosePlayerEffect {
    pub fn new(
        chooser: PlayerFilter,
        filter: PlayerFilter,
        tag: impl Into<crate::tag::TagKey>,
    ) -> Self {
        Self {
            chooser,
            filter,
            tag: tag.into(),
            excluded_tags: Vec::new(),
            random: false,
            remember_as_chosen_player: false,
            accumulate_into: None,
            secretly: false,
        }
    }

    /// Keep the remembered choice hidden until it is revealed.
    pub fn secretly(mut self) -> Self {
        self.secretly = true;
        self
    }

    /// Choose a player not already in `tag`, then add the choice to it.
    pub fn accumulating_into(mut self, tag: impl Into<crate::tag::TagKey>) -> Self {
        self.accumulate_into = Some(tag.into());
        self
    }

    pub fn excluding_tags(mut self, tags: Vec<crate::tag::TagKey>) -> Self {
        self.excluded_tags = tags;
        self
    }

    pub fn at_random(mut self) -> Self {
        self.random = true;
        self
    }

    pub fn remember_as_chosen_player(mut self) -> Self {
        self.remember_as_chosen_player = true;
        self
    }
}

/// Printed relationship among the child effects of a sequence.
///
/// All variants execute in order. `Coordinated` records that the children
/// came from one Oracle clause joined by "and" (rather than from successive
/// sentences), allowing typed renderers to preserve the shared verb/subject
/// without guessing from adjacent runtime effects. `ResultConjunction` is the
/// narrower grammar-confirmed form created for an explicit "If/When you do"
/// result body; it lets that wrapper restore the source conjunction without
/// overriding older coordinated specialist surfaces.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub enum SequenceSurface {
    #[default]
    Sequential,
    /// The sequence begins an authored source sentence introduced by
    /// "Then". It executes like an ordinary sequential sequence; the
    /// distinction exists only so compiled text can preserve that explicit
    /// ordering connective.
    SentenceLeadingThen,
    /// The sequence contains an authored same-sentence `, then` boundary.
    /// It executes in ordinary sequential scope; the distinction exists so
    /// compiled text does not normalize the connective to `and`.
    CommaThen,
    /// Every boundary in a three-or-more-action sequence was authored as
    /// `, then`. This is distinct from `CommaThen`, which can also represent
    /// a single trailing `, then` after an ordinary comma-separated list.
    RepeatedCommaThen,
    Coordinated,
    CoordinatedLeadingDuration,
    ResultConjunction {
        leading_duration: bool,
    },
}

impl SequenceSurface {
    /// Whether the sequence's children share one coordinated target scope.
    ///
    /// Sentence-leading and same-sentence "then" surfaces remain ordinary
    /// sequential scopes even though they carry compiled-text provenance.
    pub const fn is_coordinated(self) -> bool {
        matches!(
            self,
            Self::Coordinated | Self::CoordinatedLeadingDuration | Self::ResultConjunction { .. }
        )
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct SequenceEffect<E> {
    pub effects: Vec<E>,
    pub surface: SequenceSurface,
    /// Optional authored label on a numeric result-table row.
    pub result_label: Option<String>,
}

impl<E> SequenceEffect<E> {
    pub fn new(effects: Vec<E>) -> Self {
        Self {
            effects,
            surface: SequenceSurface::Sequential,
            result_label: None,
        }
    }

    pub fn sentence_leading_then(effects: Vec<E>) -> Self {
        Self {
            effects,
            surface: SequenceSurface::SentenceLeadingThen,
            result_label: None,
        }
    }

    pub fn comma_then(effects: Vec<E>) -> Self {
        Self {
            effects,
            surface: SequenceSurface::CommaThen,
            result_label: None,
        }
    }

    pub fn repeated_comma_then(effects: Vec<E>) -> Self {
        Self {
            effects,
            surface: SequenceSurface::RepeatedCommaThen,
            result_label: None,
        }
    }

    pub fn coordinated(effects: Vec<E>) -> Self {
        Self {
            effects,
            surface: SequenceSurface::Coordinated,
            result_label: None,
        }
    }

    pub fn coordinated_with_leading_duration(effects: Vec<E>) -> Self {
        Self {
            effects,
            surface: SequenceSurface::CoordinatedLeadingDuration,
            result_label: None,
        }
    }

    pub fn result_conjunction(effects: Vec<E>, leading_duration: bool) -> Self {
        Self {
            effects,
            surface: SequenceSurface::ResultConjunction { leading_duration },
            result_label: None,
        }
    }

    pub fn result_labeled(effects: Vec<E>, label: impl Into<String>) -> Self {
        Self {
            effects,
            surface: SequenceSurface::Sequential,
            result_label: Some(label.into()),
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ManaRestrictedEffect<E> {
    pub effects: Vec<E>,
    pub restrictions: Vec<crate::ManaUsageRestriction<E>>,
}

impl<E> ManaRestrictedEffect<E> {
    pub fn new(effects: Vec<E>, restrictions: Vec<crate::ManaUsageRestriction<E>>) -> Self {
        Self {
            effects,
            restrictions,
        }
    }
}

/// How long mana produced by a wrapped effect is retained in its owner's mana
/// pool as steps and phases end.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum ManaRetentionDuration {
    EndOfCombat,
    EndOfTurn,
}

/// Runs child effects while marking every mana unit they produce with a
/// retention duration.
///
/// Retention is carried by the individual mana units rather than by a player
/// or color, so unrelated mana in the same pool still empties normally.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ManaRetainedEffect<E> {
    pub effects: Vec<E>,
    pub duration: ManaRetentionDuration,
}

impl<E> ManaRetainedEffect<E> {
    pub fn new(effects: Vec<E>, duration: ManaRetentionDuration) -> Self {
        Self { effects, duration }
    }

    pub fn until_end_of_combat(effects: Vec<E>) -> Self {
        Self::new(effects, ManaRetentionDuration::EndOfCombat)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct MayEffect<E> {
    /// Bind an optional total-cost result to its authored payment label.
    /// The runtime retains the actual payer and result, never inferred text.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if="Option::is_none"))]
    pub payment_receipt: Option<String>,
    pub decider: Option<PlayerFilter>,
    pub effects: Vec<E>,
    /// The complete optional program is a cost, paid atomically before its
    /// successful outcome can enable a following "if you do" instruction.
    #[cfg_attr(feature = "serde", serde(default))]
    pub pay_as_cost: bool,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct UnlessPaysEffect<E> {
    pub player: PlayerFilter,
    pub effects: Vec<E>,
    pub cost: crate::cost_model::TotalCost<crate::cost_model::Cost<E>>,
    /// Preserve an authored leading surface such as
    /// "unless you sacrifice ..., sacrifice this creature" instead of the
    /// ordinary trailing "sacrifice this creature unless ..." surface.
    pub leading_surface: bool,
    /// The payment is available before a surrounding delayed step rather than
    /// when this wrapper would resolve.
    pub before_delayed_step: bool,
}

/// The keyword whose whole optional upkeep cost is being paid.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk)]
pub enum UpkeepPaymentKind {
    #[default]
    Cumulative,
    Echo,
    /// An ordinary repeated payment with no named upkeep-cost identity.
    PerSourceCounter(CounterType),
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct CumulativeUpkeepEffect<E> {
    pub player: PlayerFilter,
    pub payment: Vec<E>,
    pub failure: Vec<E>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub kind: UpkeepPaymentKind,
}

impl<E> CumulativeUpkeepEffect<E> {
    pub fn with_kind(mut self, kind: UpkeepPaymentKind) -> Self { self.kind = kind; self }
    pub fn echo(player: PlayerFilter, payment: Vec<E>, failure: Vec<E>) -> Self {
        Self::new(player, payment, failure).with_kind(UpkeepPaymentKind::Echo)
    }
    pub fn new(player: PlayerFilter, payment: Vec<E>, failure: Vec<E>) -> Self {
        Self {
            kind: UpkeepPaymentKind::Cumulative,
            player,
            payment,
            failure,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct UnlessActionEffect<E> {
    pub player: PlayerFilter,
    pub effects: Vec<E>,
    pub alternative: Vec<E>,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct CollectManaPaymentsEffect<E> {
    /// Resolve this complete program with X equal to the accepted payments.
    /// Every in-game player may contribute, starting with the controller.
    pub effects: Vec<E>,
}

impl<E> CollectManaPaymentsEffect<E> {
    pub fn new(effects: Vec<E>) -> Self { Self { effects } }
}

/// A die-result table row that fixes X ("1—9 | X is one.", Wand of Wonder):
/// run `effects` with X equal to `value`.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct BindXValueEffect<E> {
    pub value: Value,
    pub effects: Vec<E>,
}

impl<E> BindXValueEffect<E> {
    pub fn new(value: Value, effects: Vec<E>) -> Self {
        Self { value, effects }
    }
}


#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ForPlayersEffect<E> {
    pub filter: PlayerFilter,
    pub effects: Vec<E>,
    /// Complete the body for one player before proceeding to the next.
    #[cfg_attr(feature = "serde", serde(default))]
    pub sequential: bool,
    pub starting_with_controller: bool,
    pub stop_after_first_happened: bool,
    /// "For each opponent who has three or more poison counters as you cast
    /// this spell, put up to one target ..." (Geth's Summons): the per-player
    /// condition fixes, as the spell is cast, which players' iterations
    /// announce targets (CR 601.2c). It is not rechecked on resolution; a
    /// player without announced targets has nothing to act on.
    #[cfg_attr(feature = "serde", serde(default))]
    pub announcement_condition: Option<crate::value_model::Condition>,
}

/// Execute a body once for each announced target slot in a dynamic range.
/// The target list is chosen while casting; an illegal slot still runs
/// non-target instructions in its body while exposing no active target.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ForEachAnnouncedTargetSlotEffect<E> {
    pub target_spec: ChooseSpec,
    pub start: Value,
    pub count: Value,
    pub effects: Vec<E>,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ForEachTaggedEffect<E> {
    pub tag: crate::tag::TagKey,
    pub effects: Vec<E>,
    /// When present, bind the iterated player to the controller recorded by
    /// the latest block event in which the iterated creature was blocked by
    /// an object from this tagged set. This is distinct from the controller
    /// captured when the outer effect later tagged the creature.
    pub controller_at_last_blocked_by: Option<crate::tag::TagKey>,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ForEachControllerOfTaggedEffect<E> {
    pub tag: crate::tag::TagKey,
    pub effects: Vec<E>,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ForEachTaggedPlayerEffect<E> {
    pub tag: crate::tag::TagKey,
    pub effects: Vec<E>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub require_evidence: bool,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct ReflexiveTriggerEffect<E> {
    pub condition: EffectId,
    pub predicate: EffectPredicate,
    pub effects: Vec<E>,
    pub choices: Vec<ChooseSpec>,
    /// Intervening-if of the reflexive ability ("When you do, if ...",
    /// CR 603.4): the ability triggers only when this holds as the
    /// antecedent event happens. The resolution-time recheck is part of
    /// `effects`.
    #[cfg_attr(feature = "serde", serde(default))]
    pub intervening_if: Option<crate::value_model::Condition>,
}

/// Reveal the subtype previously chosen secretly for this source by the payer.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, Default, TagKeyWalk)]
pub struct RevealChosenSubtypeEffect;

/// "Reveal the player you chose" (Stalking Leonin, Guardian Archon,
/// Emissary of Grudges): reveal the player the payer secretly chose for this
/// source; from then on it is the source's public chosen player.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, Default, TagKeyWalk)]
pub struct RevealChosenPlayerEffect;

/// The next occurrences of a scheduled turn unit, with no current-turn expiry.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum ScheduledSkipKind {
    UntapStep,
    CombatPhase,
    Turn,
    DrawStep,
    /// "Take an extra turn after this one. Skip the untap step of that turn."
    /// (Savor the Moment): bound to the extra turn created by the same
    /// resolution, not to the player's next untap step.
    UntapStepOfCreatedExtraTurn,
    /// Applies only to this turn. Multiple sources expire together.
    DrawStepThisTurn,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct SkipScheduledEffect {
    pub player: PlayerFilter,
    pub kind: ScheduledSkipKind,
    pub count: u32,
}

/// A resolving spell/ability creates a multi-use damage multiplier for its
/// duration. Its controller is captured on resolution, independently of the
/// source's later controller, zone, or continued existence.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct RegisterDamageMultiplierEffect {
    pub source_filter: crate::filter_model::ObjectFilter,
    pub target_player_filter: Option<crate::filter_model::PlayerFilter>,
    pub target_object_filter: Option<crate::filter_model::ObjectFilter>,
    pub factor: u32,
    pub combat_only: bool,
    pub noncombat_only: bool,
    pub mode: ReplacementApplyMode,
    /// A non-multiplying amount change registered the same way: "it deals 2
    /// damage to that permanent or player instead" (Equal Treatment) or "half
    /// that damage". When present it replaces `factor` (CR 614.1a, 616.1).
    #[cfg_attr(feature = "serde", serde(default))]
    pub amount_override: Option<crate::AmountModifierSpec>,
    /// "1 or more damage": the proposed amount must be at least this.
    #[cfg_attr(feature = "serde", serde(default))]
    pub minimum: Option<u32>,
}

/// One source deals one amount to the complete union of recipients at once.
/// Specs are resolution references or quantified groups, not fresh choices.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct DealDamageToRecipientsEffect {
    pub amount: Value,
    pub recipients: Vec<ChooseSpec>,
}

/// How an explicitly identified damage-source set survives state changes.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub enum DamageSourceSetBinding {
    #[default]
    LiveMembers,
    /// Only exact captured battlefield incarnations. A departed member uses
    /// its actual last-known receipt, never a later object of the same card.
    CapturedIncarnations,
}

/// Whether independently bound damage sources share recipients or each hit itself.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub enum DamageRecipientSetBinding {
    #[default]
    SharedSet,
    /// One assignment per source: (source, that exact same object, its amount).
    EachSource,
}

/// All sources deal their own evaluated amount in one simultaneous occurrence.
/// The complete source set and each source's amount are captured before damage.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct DealDamageBySourcesEffect {
    pub sources: Vec<ChooseSpec>,
    /// Original authored groups for declaration-aware presentation. Execution
    /// uses the corresponding captured `sources`, never chooses again.
    pub source_declarations: Vec<ChooseSpec>,
    pub amount: Value,
    pub target: ChooseSpec,
    #[cfg_attr(feature = "serde", serde(default))]
    pub source_binding: DamageSourceSetBinding,
    #[cfg_attr(feature = "serde", serde(default))]
    pub recipient_binding: DamageRecipientSetBinding,
    #[cfg_attr(feature = "serde", serde(default))]
    pub unpreventable: bool,
}

impl DealDamageBySourcesEffect {
    pub fn new(sources: Vec<ChooseSpec>, amount: Value, target: ChooseSpec) -> Self {
        Self {
            sources,
            source_binding: DamageSourceSetBinding::LiveMembers,
            recipient_binding: DamageRecipientSetBinding::SharedSet,
            unpreventable: false,
            source_declarations: Vec::new(),
            amount,
            target,
        }
    }
    pub fn with_recipient_binding(mut self, binding: DamageRecipientSetBinding) -> Self {
        self.recipient_binding = binding;
        self
    }
    pub fn with_unpreventable(mut self, unpreventable: bool) -> Self {
        self.unpreventable = unpreventable;
        self
    }
    pub fn with_source_binding(mut self, binding: DamageSourceSetBinding) -> Self {
        self.source_binding = binding;
        self
    }
    pub fn with_source_declarations(mut self, declarations: Vec<ChooseSpec>) -> Self {
        self.source_declarations = declarations;
        self
    }
}

/// One source deals independently computed amounts to a captured object set.
/// Each amount can refer to that recipient or its controller. Every amount is
/// evaluated before any original damage result or added instruction executes.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct DealDamageEachEffect {
    pub amount: Value,
    pub filter: ObjectFilter,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct RegisterManaSpendPermissionEffect {
    pub permission: crate::ManaSpendPermission,
    pub until: Until,
    pub display: String,
}

/// A resolving instruction captures its additive replacement amount once.
/// The registered modifier keeps this controller and duration after source exit.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct RegisterDamageAdditionEffect {
    pub source_filter: crate::filter_model::ObjectFilter,
    pub target_player_filter: Option<crate::filter_model::PlayerFilter>,
    pub target_object_filter: Option<crate::filter_model::ObjectFilter>,
    pub delta: Value,
    pub noncombat_only: bool,
    pub mode: ReplacementApplyMode,
}

/// What a loyalty-activation allowance relaxes this turn (CR 606.3 lets each
/// permanent activate one loyalty ability per turn, at sorcery speed).
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum LoyaltyActivationAllowance {
    /// One more activation ("once this turn as though none ... have been activated").
    ExtraActivation,
    /// Loyalty abilities may be activated any time the player could cast an
    /// instant, on any player's turn.
    InstantSpeed,
    /// Replace the default limit of one with two. Repeated grants are redundant.
    TwiceThisTurn,
}

/// Which permanents a loyalty-activation allowance covers.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub enum LoyaltyActivationScope {
    /// The resolving ability's source ("loyalty abilities of Kaito").
    Source,
    /// Each planeswalker the resolving player controls as the effect
    /// resolves ("For each planeswalker you control, ...").
    EachControlledPlaneswalkerNow,
    /// Planeswalkers the resolving player controls at any time this turn,
    /// optionally of one subtype ("Jace planeswalkers you control").
    ControlledPlaneswalkers { subtype: Option<Subtype> },
    /// The ordinary resolved object selector, including explicit targets.
    Objects(ChooseSpec),
}

/// Relax the loyalty-ability activation rule for the rest of this turn.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct GrantLoyaltyActivationAllowanceEffect {
    pub scope: LoyaltyActivationScope,
    pub allowance: LoyaltyActivationAllowance,
}

impl GrantLoyaltyActivationAllowanceEffect {
    pub fn new(scope: LoyaltyActivationScope, allowance: LoyaltyActivationAllowance) -> Self {
        Self { scope, allowance }
    }
}

/// "Until end of turn, you may tap lands you don't control for mana."
/// (Piracy): for the rest of this turn `player` may activate the {T} mana
/// abilities of lands they don't control (CR 605.3a: the activator controls
/// the ability and gets the mana). Spending restrictions active while this
/// resolves ("Spend this mana only to cast spells.") bind every mana produced
/// through the permission.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct GrantTapUncontrolledLandsForManaEffect {
    pub player: PlayerFilter,
}

impl GrantTapUncontrolledLandsForManaEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }
}

/// "Until end of turn, any time you could activate a mana ability, you may
/// pay 1 life. If you do, add {C}." (Channel): for the rest of this turn
/// `player` has a mana ability of their own, not tied to any permanent
/// (CR 605.1a), whose cost is `life_cost` life and which adds `mana`. It can
/// be activated whenever that player could activate a mana ability, including
/// while paying a cost (CR 605.3a).
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct GrantPayLifeManaAbilityUntilEndOfTurnEffect {
    pub player: PlayerFilter,
    pub life_cost: u32,
    pub mana: Vec<crate::mana::ManaSymbol>,
}

impl GrantPayLifeManaAbilityUntilEndOfTurnEffect {
    pub fn new(player: PlayerFilter, life_cost: u32, mana: Vec<crate::mana::ManaSymbol>) -> Self {
        Self {
            player,
            life_cost,
            mana,
        }
    }
}

#[cfg(all(test, feature = "serde"))]
mod program_compatibility_tests {
    use super::*;
    use crate::Zone;

    #[test]
    fn casualty_payload_retains_the_exact_cost_and_accepts_legacy_units() {
        let legacy: crate::VariableCasualtyPlaneswalkerCopyEffect = serde_json::from_str("null").unwrap();
        assert_eq!(legacy.cost_ref, crate::OptionalCostRef::from("Casualty"));
        let bound = legacy.with_cost_ref(crate::OptionalCostRef::with_discriminator(
            crate::OptionalCostKind::Casualty, "printed-2"));
        let roundtrip = serde_json::from_value::<crate::VariableCasualtyPlaneswalkerCopyEffect>(
            serde_json::to_value(&bound).unwrap()).unwrap();
        assert_eq!(roundtrip, bound);
    }

    #[test]
    fn legacy_copy_and_choice_payloads_default_new_program_options() {
        let copy = crate::CopySpellEffect::single(ChooseSpec::Source);
        let mut payload = serde_json::to_value(&copy).unwrap();
        payload.as_object_mut().unwrap().remove("set_base_loyalty");
        let legacy: crate::CopySpellEffect = serde_json::from_value(payload).unwrap();
        assert_eq!(legacy.set_base_loyalty, None);
        let copy = copy.with_set_base_loyalty(Value::PowerOf(Box::new(ChooseSpec::tagged("paid"))));
        assert_eq!(serde_json::from_value::<crate::CopySpellEffect>(serde_json::to_value(&copy).unwrap()).unwrap(), copy);
        let mut selection = crate::ChooseObjectsEffect::new(ObjectFilter::default(), 1, PlayerFilter::You, "choice");
        let mut payload = serde_json::to_value(&selection).unwrap();
        payload.as_object_mut().unwrap().remove("public_selection");
        assert!(!serde_json::from_value::<crate::ChooseObjectsEffect>(payload).unwrap().public_selection);
        selection.public_selection = true;
        assert!(serde_json::from_value::<crate::ChooseObjectsEffect>(serde_json::to_value(&selection).unwrap()).unwrap().public_selection);
        let mut exile = crate::ExileEffect::with_spec(ChooseSpec::Source);
        let mut payload = serde_json::to_value(&exile).unwrap();
        payload.as_object_mut().unwrap().remove("remember_on_source");
        assert!(!serde_json::from_value::<crate::ExileEffect>(payload).unwrap().remember_on_source);
        exile.remember_on_source = true;
        assert!(serde_json::from_value::<crate::ExileEffect>(serde_json::to_value(&exile).unwrap()).unwrap().remember_on_source);
    }

    #[test]
    fn legacy_tagged_permissions_default_to_their_original_reference_policy() {
        let mut permission = GrantPlayTaggedEffect::<()>::new(
            "card".into(), PlayerFilter::You, GrantPlayTaggedDuration::UntilEndOfTurn, false, false,
        );
        let legacy = serde_json::to_value(&permission).unwrap();
        assert!(legacy.get("exact_tagged_objects").is_none());
        let restored: GrantPlayTaggedEffect<()> = serde_json::from_value(legacy).unwrap();
        assert!(!restored.exact_tagged_objects);
        permission.exact_tagged_objects = true;
        let restored: GrantPlayTaggedEffect<()> = serde_json::from_value(serde_json::to_value(&permission).unwrap()).unwrap();
        assert!(restored.exact_tagged_objects);
    }

    #[test]
    fn retained_snapshot_quantity_round_trips_with_its_filter_and_tag() {
        let value = Value::TaggedSnapshotCount {
            tag: "retained".into(), filter: ObjectFilter::default().in_zone(Zone::Hand),
        };
        assert_eq!(serde_json::from_value::<Value>(serde_json::to_value(&value).unwrap()).unwrap(), value);
    }
}

/// A named action receipt, composed after the operations that implement it.
/// `objects` is an untargeted or explicitly targeted ordinary object operand;
/// absence records one action with no affected object packet.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct PerformNamedActionEffect {
    pub label: String,
    #[cfg_attr(feature="serde",serde(default,skip_serializing_if="Option::is_none"))]
    pub performer: Option<ChooseSpec>,
    pub objects: Option<ChooseSpec>,
    /// Exact prior instruction receipt, independent of later selections.
    #[cfg_attr(feature = "serde", serde(default))]
    pub prior_objects: Option<(EffectId, crate::PriorEffectAction)>,
}

/// The owner that authorizes an operation completion receipt. Material
/// quantities and incidental events are never completion evidence.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk)]
pub enum NamedActionProgramCompletion {
    #[default]
    ProgramCompleted,
    AcceptedPayment,
    /// Complete only when the explicitly bound original object packet is nonempty.
    NonemptyObjects,
    /// Capture `objects` before proposing the action. Completion remains a
    /// full-program boundary, independent of whether the set is empty.
    ProposedObjects,
    /// Capture inputs before replacement, but publish completion only when the
    /// original child program reports at least one choice and all were available.
    ProposedObjectsWithAvailableChoices,
}
impl NamedActionProgramCompletion {
    pub fn captures_proposed_objects(self) -> bool {
        matches!(self, Self::ProposedObjects | Self::ProposedObjectsWithAvailableChoices)
    }
}

/// A named operation whose ordinary program is proposed before it executes.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub struct NamedActionProgramEffect<E> {
    #[cfg_attr(feature = "serde", serde(default))]
    pub completion: NamedActionProgramCompletion,
    #[cfg_attr(feature = "serde", serde(default))]
    pub objects: Option<ChooseSpec>,
    pub label: String,
    pub player: PlayerFilter,
    pub effects: Vec<E>,
}
/// Instruction to activate one current ability of an object while waiving
/// every component of its activation cost. Optionality is ordinary May.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ActivateAbilityWithoutCostsEffect {
    pub source: ChooseSpec,
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub designation: Option<String>,
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub invocation_action: Option<String>,
}
