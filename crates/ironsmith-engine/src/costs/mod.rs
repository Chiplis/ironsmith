//! Modular cost system for MTG.
//!
//! This module provides the `Cost` wrapper and shared infrastructure for cost payment.
//! Most non-mana costs now execute through [`CostEffect`], which routes them through
//! the normal effect pipeline while preserving the `CostPayer` interface.
//!
//! # Module Structure
//!
//! ```text
//! costs/
//!   mod.rs              - This file, module organization and Cost wrapper
//!   cost_effect.rs      - Effect-backed CostPayer implementation
//!   payer_trait.rs      - CostPayer trait definition and CostContext
//!   mana.rs             - ManaPaymentCost implementation
//!   non-mana costs      - Effect-backed via CostEffect
//! ```
//!
//! # Usage
//!
//! Costs can be checked and paid through the `CostPayer` trait:
//!
//! ```ignore
//! use ironsmith::costs::{Cost, CostContext};
//!
//! let cost = Cost::tap();
//! let ctx = CostContext::new(permanent_id, player_id);
//!
//! // Check if cost can be paid
//! if cost.can_pay(&game, &ctx).is_ok() {
//!     cost.pay(&mut game, &mut ctx)?;
//! }
//! ```

mod cost_effect;
mod discard_allocation;
pub(crate) use discard_allocation::distinct_discard_assignment_exists;
mod dynamic_mana;
mod life_representation;
mod mana;
mod payer_trait;
pub(crate) use payer_trait::{check_effect_cost_program, payment_event_cause};
mod prepared_payment;
mod processing_mode;
pub(crate) use prepared_payment::{
    PaymentScope, acknowledged_total_cost, acknowledged_payment_program_outcome,
    execute_total_cost_program_action, prepare_total_cost, prepare_polled_object_payment,
    prepare_total_cost_program_action, select_payable_total_cost,
    total_cost_supports_prepared_program,
};

// Re-export the trait and context
pub use payer_trait::{
    CostCheckContext, can_pay_with_check_context, can_potentially_pay_with_check_context,
};
pub use payer_trait::{
    CostContext, CostPayer, CostPaymentReceipt, CostPaymentResult, PaymentReason,
    PotentialManaQuery,
};
pub use processing_mode::CostProcessingMode;

// Re-export all cost implementations
pub use cost_effect::CostEffect;
pub use dynamic_mana::DynamicManaPaymentCost;
pub use mana::ManaPaymentCost;
pub(crate) use mana::{
    pay_mana_cost_with_choices, pay_mana_cost_with_choices_and_outputs,

};

use crate::color::ColorSet;
use crate::filter::ObjectFilter;
use crate::mana::ManaCost;
use crate::object::CounterType;
use crate::types::CardType;
use std::sync::Arc;

/// A wrapper around a boxed CostPayer trait object.
///
/// This provides a convenient way to work with costs as values while
/// maintaining the flexibility of trait objects.
pub struct Cost(pub Arc<dyn CostPayer>, Option<Arc<RetainedCostModel>>);

#[derive(Clone)]
struct RetainedCostModel {
    payer: std::sync::Weak<dyn CostPayer>,
    model: ironsmith_core::Cost<crate::effect::Effect>,
}

impl std::fmt::Debug for Cost {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_tuple("Cost").field(&self.0).finish()
    }
}

impl Clone for Cost {
    fn clone(&self) -> Self {
        Cost(Arc::clone(&self.0), self.1.clone())
    }
}

impl PartialEq for Cost {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
            || crate::ability_program_identity::costs_match(self, other)
    }
}

impl Cost {
    /// Create a new Cost from any CostPayer implementation.
    pub fn new<C: CostPayer + 'static>(payer: C) -> Self {
        Cost(Arc::new(payer), None)
    }

    /// Return the complete lowered cost model while it still describes this
    /// payer. Nested effects retain their own executable transport models.
    pub fn compiled_model(&self) -> Option<&ironsmith_core::Cost<crate::effect::Effect>> {
        let retained = self.1.as_ref()?;
        let payer = retained.payer.upgrade()?;
        if !Arc::ptr_eq(&payer, &self.0) {
            return None;
        }
        Some(&retained.model)
    }

    fn with_model(mut self, model: ironsmith_core::Cost<crate::effect::Effect>) -> Self {
        self.1 = Some(Arc::new(RetainedCostModel {
            payer: Arc::downgrade(&self.0),
            model,
        }));
        self
    }

    // ========================================================================
    // Convenience constructors
    // ========================================================================

    /// Create a tap cost ({T}).
    pub fn tap() -> Self {
        Self::effect(crate::effects::TapEffect::source())
    }

    /// Create an untap cost ({Q}).
    pub fn untap() -> Self {
        Self::effect(crate::effects::UntapEffect::with_spec(
            crate::target::ChooseSpec::Source,
        ))
    }

    /// Create a life payment cost.
    pub fn life(amount: u32) -> Self {
        let Ok(scalar) = i32::try_from(amount) else {
            return Self::new(life_representation::UnrepresentableLifePayment { amount });
        };
        Self::effect(crate::effects::PayLifeEffect::you(scalar)).with_model(
            ironsmith_core::Cost::Life(crate::effect::Value::Fixed(scalar)),
        )
    }

    /// Create a mana cost.
    pub fn mana(cost: ManaCost) -> Self {
        let model = ironsmith_core::Cost::Mana(cost.clone());
        let mut payment = Self::new(ManaPaymentCost::new(cost));
        payment.1 = Some(Arc::new(RetainedCostModel {
            payer: Arc::downgrade(&payment.0),
            model,
        }));
        payment
    }

    /// Create a dynamic mana cost. These are resolved by total-cost payment
    /// helpers with an execution context before ordinary mana payment.
    pub fn dynamic_mana(cost: ironsmith_core::DynamicManaCost) -> Self {
        let model = ironsmith_core::Cost::DynamicMana(cost.clone());
        Self::new(DynamicManaPaymentCost::new(cost)).with_model(model)
    }

    /// Create a cost backed by an effect executor.
    pub fn effect<E: crate::effects::CostExecutableEffect + 'static>(effect: E) -> Self {
        let payer = CostEffect::new(effect);
        let model = ironsmith_core::Cost::Effect(payer.effect().clone());
        Self::new(payer).with_model(model)
    }

    /// Create a cost from an erased effect after validating cost execution support.
    pub fn try_effect(effect: crate::effect::Effect) -> Result<Self, String> {
        CostEffect::try_new(effect).map(|payer| {
            let model = ironsmith_core::Cost::Effect(payer.effect().clone());
            Self::new(payer).with_model(model)
        })
    }

    /// Convert a sequence of erased effects into a component-wise total cost.
    pub fn try_effects(
        effects: impl IntoIterator<Item = crate::effect::Effect>,
    ) -> Result<crate::cost::TotalCost, String> {
        effects
            .into_iter()
            .map(Self::try_from_runtime_effect)
            .collect::<Result<Vec<_>, _>>()
            .map(crate::cost::TotalCost::from_costs)
    }

    /// Create a cost from an effect value after validating that the runtime effect
    /// explicitly opted into cost execution.
    pub(crate) fn validated_effect(effect: crate::effect::Effect) -> Self {
        Self::try_effect(effect).expect("attempted to use a non-cost effect as a cost")
    }

    /// Convert a runtime effect into a canonical cost component.
    pub fn try_from_runtime_effect(effect: crate::effect::Effect) -> Result<Self, String> {
        if let Some(amount) = effect.0.pay_life_amount() {
            return Ok(Self::life(amount));
        }
        if let Some((count, color_filter)) = effect.0.exile_from_hand_cost_info() {
            return Ok(Self::exile_from_hand(count, color_filter));
        }
        if effect
            .downcast_ref::<crate::effects::SacrificeTargetEffect>()
            .is_some_and(|sacrifice| sacrifice.target.source_reference_surface().is_some())
        {
            return Self::try_effect(effect);
        }
        if effect.0.is_sacrifice_source_cost() {
            return Ok(Self::sacrifice_self());
        }
        if effect.0.is_tap_source_cost() {
            return Ok(Self::tap());
        }
        if effect.0.is_untap_source_cost() {
            return Ok(Self::untap());
        }
        Self::try_effect(effect)
    }

    /// Interpret a shared core cost model into the runtime cost payer wrapper.
    pub fn from_model(model: ironsmith_core::Cost<crate::effect::Effect>) -> Result<Self, String> {
        let retained = model.clone();
        let mut cost = Self::from_model_inner(model)?;
        cost.1 = Some(Arc::new(RetainedCostModel {
            payer: Arc::downgrade(&cost.0),
            model: retained,
        }));
        Ok(cost)
    }

    fn from_model_inner(
        model: ironsmith_core::Cost<crate::effect::Effect>,
    ) -> Result<Self, String> {
        fn fixed_u32(value: crate::effect::Value, context: &str) -> Result<u32, String> {
            match value {
                crate::effect::Value::Fixed(amount) if amount >= 0 => Ok(amount as u32),
                other => Err(format!(
                    "{context} requires a fixed non-negative value, got {other:?}"
                )),
            }
        }

        Ok(match model {
            ironsmith_core::Cost::Mana(mana) => Self::mana(mana),
            ironsmith_core::Cost::DynamicMana(dynamic_mana) => Self::dynamic_mana(dynamic_mana),
            ironsmith_core::Cost::Tap => Self::tap(),
            ironsmith_core::Cost::Untap => Self::untap(),
            ironsmith_core::Cost::DiscardSource => Self::discard_source(),
            ironsmith_core::Cost::SacrificeSelf => Self::sacrifice_self(),
            ironsmith_core::Cost::Sacrifice(filter) => Self::sacrifice(filter),
            ironsmith_core::Cost::Discard { count, card_types } => {
                Self::discard_types(count, card_types)
            }
            ironsmith_core::Cost::DiscardHand => Self::discard_hand(),
            ironsmith_core::Cost::RemoveCounters {
                counter_type,
                count,
            } => Self::remove_counters(counter_type, count),
            ironsmith_core::Cost::AddCounters {
                counter_type,
                count,
            } => Self::add_counters(counter_type, count),
            ironsmith_core::Cost::RemoveAnyCountersFromSource {
                counter_type,
                display_x,
                remove_all,
            } => {
                if remove_all {
                    Self::remove_all_counters_from_source(counter_type)
                } else {
                    Self::remove_any_counters_from_source(counter_type, display_x)
                }
            }
            ironsmith_core::Cost::Energy(amount) => Self::try_effect(crate::effect::Effect::new(
                crate::effects::PayEnergyEffect::new(
                    amount,
                    crate::target::ChooseSpec::Player(crate::target::PlayerFilter::You),
                ),
            ))
            .map_err(|detail| format!("energy cost is not cost-executable: {detail}"))?,
            ironsmith_core::Cost::Mill(count) => Self::mill(fixed_u32(count, "mill cost")?),
            ironsmith_core::Cost::Life(amount) => Self::life(fixed_u32(amount, "life cost")?),
            ironsmith_core::Cost::ExileSelf => Self::exile_self(),
            ironsmith_core::Cost::ExileFromHand {
                count,
                color_filter,
            } => Self::exile_from_hand(count, color_filter),
            ironsmith_core::Cost::ExileFromGraveyard { count, card_types } => {
                Self::exile_from_graveyard_types(count, card_types)
            }
            ironsmith_core::Cost::ReturnSelfToHand => Self::return_self_to_hand(),
            ironsmith_core::Cost::Effect(effect) => Self::try_from_runtime_effect(effect)
                .map_err(|detail| format!("effect-backed cost is not cost-executable: {detail}"))?,
        })
    }

    /// Create a sacrifice self cost.
    pub fn sacrifice_self() -> Self {
        Self::validated_effect(crate::effect::Effect::sacrifice_source())
    }

    /// Create a sacrifice another permanent cost.
    pub fn sacrifice(filter: ObjectFilter) -> Self {
        let model = ironsmith_core::Cost::Sacrifice(filter.clone());
        Self::validated_effect(crate::effect::Effect::sacrifice(filter, 1)).with_model(model)
    }

    /// Create a discard cards cost.
    pub fn discard(count: u32, card_type: Option<CardType>) -> Self {
        Self::discard_types(count, card_type.into_iter().collect())
    }

    /// Create a discard cards cost with one-or-more allowed card types.
    pub fn discard_types(count: u32, card_types: Vec<CardType>) -> Self {
        let model = ironsmith_core::Cost::Discard {
            count,
            card_types: card_types.clone(),
        };
        let card_filter = if card_types.is_empty() {
            None
        } else {
            Some(crate::filter::ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                zone: Some(crate::zone::Zone::Hand),
                card_types,
                ..Default::default()
            }))
        };
        Self::validated_effect(crate::effect::Effect::new(
            crate::effects::DiscardEffect::new_with_filter(
                count as i32,
                crate::target::PlayerFilter::You,
                false,
                card_filter,
            )
            .with_tag("discarded_cost"),
        ))
        .with_model(model)
    }

    /// Create a discard hand cost.
    pub fn discard_hand() -> Self {
        Self::validated_effect(crate::effect::Effect::discard_hand())
    }

    /// Create a discard-this-card cost.
    pub fn discard_source() -> Self {
        Self::validated_effect(crate::effect::Effect::discard_source_as_cost())
            .with_model(ironsmith_core::Cost::DiscardSource)
    }

    /// Create an exile self cost.
    pub fn exile_self() -> Self {
        Self::validated_effect(crate::effect::Effect::exile_source_as_cost())
    }

    /// Create an exile from graveyard cost.
    pub fn exile_from_graveyard(count: u32, card_type: Option<CardType>) -> Self {
        Self::exile_from_graveyard_types(count, card_type.into_iter().collect())
    }

    /// Create an exile-from-graveyard cost with one-or-more allowed card types.
    pub fn exile_from_graveyard_types(count: u32, card_types: Vec<CardType>) -> Self {
        let model = ironsmith_core::Cost::ExileFromGraveyard {
            count,
            card_types: card_types.clone(),
        };
        let mut filter = crate::filter::ObjectFilter::default()
            .in_zone(crate::zone::Zone::Graveyard)
            .owned_by(crate::target::PlayerFilter::You);
        filter.card_types = card_types;
        Self::validated_effect(crate::effect::Effect::exile_from_graveyard_as_cost(
            count, filter,
        ))
        .with_model(model)
    }

    /// Create an exile from hand cost.
    pub fn exile_from_hand(count: u32, color_filter: Option<ColorSet>) -> Self {
        Self::validated_effect(crate::effect::Effect::exile_from_hand_as_cost(
            count,
            color_filter,
        ))
        .with_model(ironsmith_core::Cost::ExileFromHand {
            count,
            color_filter,
        })
    }

    /// Create a remove counters cost.
    pub fn remove_counters(counter_type: CounterType, count: u32) -> Self {
        Self::validated_effect(crate::effect::Effect::remove_counters(
            counter_type,
            count,
            crate::target::ChooseSpec::Source,
        ))
        .with_model(ironsmith_core::Cost::RemoveCounters {
            counter_type,
            count,
        })
    }

    /// Create an add counters cost.
    pub fn add_counters(counter_type: CounterType, count: u32) -> Self {
        Self::validated_effect(crate::effect::Effect::put_counters_on_source(
            counter_type,
            count,
        ))
        .with_model(ironsmith_core::Cost::AddCounters {
            counter_type,
            count,
        })
    }

    /// Create an energy payment cost.
    pub fn energy(amount: u32) -> Self {
        Self::validated_effect(crate::effect::Effect::new(
            crate::effects::PayEnergyEffect::new(
                amount as i32,
                crate::target::ChooseSpec::Player(crate::target::PlayerFilter::You),
            ),
        ))
    }

    /// Create a reveal from hand cost.
    pub fn reveal_from_hand(count: u32, card_type: Option<CardType>) -> Self {
        Self::reveal_from_hand_with_color_filter(count, card_type, None)
    }

    /// Create a reveal from hand cost with an optional color restriction.
    pub fn reveal_from_hand_with_color_filter(
        count: impl Into<crate::effect::Value>,
        card_type: Option<CardType>,
        color_filter: Option<crate::color::ColorSet>,
    ) -> Self {
        Self::validated_effect(crate::effect::Effect::reveal_from_hand(
            count,
            card_type,
            color_filter,
        ))
    }

    /// Create a remove-any-counters-from-source cost.
    pub fn remove_any_counters_from_source(
        counter_type: Option<CounterType>,
        display_x: bool,
    ) -> Self {
        Self::validated_effect(crate::effect::Effect::remove_any_counters_from_source(
            counter_type,
            display_x,
        ))
        .with_model(ironsmith_core::Cost::RemoveAnyCountersFromSource {
            counter_type,
            display_x,
            remove_all: false,
        })
    }

    /// Create a remove-all-counters-from-source cost.
    pub fn remove_all_counters_from_source(counter_type: Option<CounterType>) -> Self {
        Self::validated_effect(crate::effect::Effect::remove_all_counters_from_source(
            counter_type,
        ))
        .with_model(ironsmith_core::Cost::RemoveAnyCountersFromSource {
            counter_type,
            display_x: false,
            remove_all: true,
        })
    }

    /// Create a return self to hand cost.
    pub fn return_self_to_hand() -> Self {
        Self::validated_effect(crate::effect::Effect::new(
            crate::effects::ReturnToHandEffect::with_spec(crate::target::ChooseSpec::Source),
        ))
    }

    /// Create a return another permanent to hand cost.
    pub fn return_to_hand(filter: ObjectFilter) -> Self {
        // CR 118.3/115.10: a cost chooses the objects it returns; it doesn't target.
        Self::validated_effect(crate::effect::Effect::new(
            crate::effects::ReturnToHandEffect::with_spec(crate::target::ChooseSpec::Object(
                filter,
            )),
        ))
    }

    /// Create a mill cost.
    pub fn mill(count: u32) -> Self {
        // The milled cards are the cost's result ("the milled card").
        Self::validated_effect(
            crate::effect::Effect::mill(count as i32).tag(ironsmith_core::tag::COST_MILLED_TAG),
        )
    }

    // ========================================================================
    // Delegate methods to inner CostPayer
    // ========================================================================

    /// Check if this cost can be paid right now.
    pub fn can_pay(
        &self,
        game: &crate::game_state::GameState,
        ctx: &CostContext,
    ) -> Result<(), crate::cost::CostPaymentError> {
        self.0.can_pay(game, ctx)
    }

    /// Check if this cost could potentially be paid.
    pub fn can_potentially_pay(
        &self,
        game: &crate::game_state::GameState,
        ctx: &CostContext,
    ) -> Result<(), crate::cost::CostPaymentError> {
        self.0.can_potentially_pay(game, ctx)
    }

    /// Pay this cost.
    pub fn pay(
        &self,
        game: &mut crate::game_state::GameState,
        ctx: &mut CostContext,
    ) -> Result<CostPaymentResult, crate::cost::CostPaymentError> {
        self.pay_with_outputs(game, ctx)
            .map(|receipt| receipt.result)
    }

    pub fn pay_with_outputs(
        &self,
        game: &mut crate::game_state::GameState,
        ctx: &mut CostContext,
    ) -> Result<CostPaymentReceipt, crate::cost::CostPaymentError> {
        self.with_payment_action_scope(game, |game| self.0.pay_with_outputs(game, ctx))
    }

    /// One cost action owns its simultaneous recipients and pending choices.
    /// A sequence's authored children own separate action identities, including
    /// when a transparent tag/result/source wrapper surrounds that sequence.
    pub(crate) fn with_payment_action_scope<T>(
        &self,
        game: &mut crate::game_state::GameState,
        body: impl FnOnce(&mut crate::game_state::GameState) -> T,
    ) -> T {
        let mut effect = self.effect_ref();
        let sequential_program = loop {
            let Some(current) = effect else {
                break false;
            };
            if current
                .downcast_ref::<crate::effects::SequenceEffect>()
                .is_some()
            {
                break true;
            }
            effect = current.0.transparent_child_effect();
        };
        // Prepared payment owners close their original group before observing
        // it and executing additions. An outer synthetic group would suppress
        // those observers until after a later cost can remove their source.
        let opened_batch = !self.is_mana_cost()
            && !sequential_program
            && !self.0.supports_prepared_payment()
            && game.open_simultaneous_action();
        let result = body(game);
        game.close_simultaneous_action(opened_batch);
        result
    }

    /// Get the display text for this cost.
    pub fn display(&self) -> String {
        self.0.display()
    }

    /// Check if this is a mana cost.
    pub fn is_mana_cost(&self) -> bool {
        self.0.is_mana_cost()
    }

    /// Check if this cost requires tapping the source.
    pub fn requires_tap(&self) -> bool {
        self.0.requires_tap()
    }

    /// Check if this cost requires untapping the source.
    pub fn requires_untap(&self) -> bool {
        self.0.requires_untap()
    }

    /// Check if this is a life payment cost.
    pub fn is_life_cost(&self) -> bool {
        self.0.is_life_cost()
    }

    /// Get the life amount if this is a life cost.
    pub fn life_amount(&self) -> Option<u32> {
        self.0.life_amount()
    }

    /// Check if this is a sacrifice self cost.
    pub fn is_sacrifice_self(&self) -> bool {
        self.0.is_sacrifice_self()
    }

    /// Check if this is a sacrifice (other permanent) cost.
    pub fn is_sacrifice(&self) -> bool {
        self.0.is_sacrifice()
    }

    /// Get the sacrifice filter if this is a sacrifice cost.
    pub fn sacrifice_filter(&self) -> Option<&ObjectFilter> {
        self.0.sacrifice_filter()
    }

    /// Check if this is a discard cost.
    pub fn is_discard(&self) -> bool {
        self.0.is_discard()
    }

    /// Get the discard details if this is a discard cost.
    pub fn discard_details(&self) -> Option<(u32, Option<crate::types::CardType>)> {
        self.0.discard_details()
    }

    /// Check if this is an exile from hand cost.
    pub fn is_exile_from_hand(&self) -> bool {
        self.0.is_exile_from_hand()
    }

    /// Get the exile from hand details if applicable.
    pub fn exile_from_hand_details(&self) -> Option<(u32, Option<crate::color::ColorSet>)> {
        self.0.exile_from_hand_details()
    }

    /// Get the exile from graveyard details if applicable.
    pub fn exile_from_graveyard_details(&self) -> Option<(u32, &[crate::types::CardType])> {
        self.0.exile_from_graveyard_details()
    }

    /// Check if this is a remove counters cost.
    pub fn is_remove_counters(&self) -> bool {
        self.0.is_remove_counters()
    }

    /// Get the mana cost if this is a mana payment cost.
    pub fn mana_cost_ref(&self) -> Option<&crate::mana::ManaCost> {
        self.0.mana_cost()
    }

    pub fn dynamic_mana_cost_ref(&self) -> Option<&ironsmith_core::DynamicManaCost> {
        self.downcast_ref::<DynamicManaPaymentCost>()
            .map(|cost| &cost.cost)
    }

    /// Get the backing effect for effect-backed costs.
    pub fn effect_ref(&self) -> Option<&crate::effect::Effect> {
        self.0.effect_ref()
    }

    /// Check if this cost needs player interaction/choice.
    pub fn needs_player_choice(&self) -> bool {
        self.0.needs_player_choice()
    }

    /// Get the processing mode for this cost.
    /// This determines how the game loop handles cost payment.
    pub fn processing_mode(&self) -> CostProcessingMode {
        self.0.processing_mode()
    }

    pub fn downcast_ref<C: 'static>(&self) -> Option<&C> {
        (&*self.0 as &dyn std::any::Any).downcast_ref::<C>()
    }
}

pub(crate) fn cost_to_payment_effect(cost: &Cost) -> Option<crate::effect::Effect> {
    if let Some(mana_cost) = cost.mana_cost_ref() {
        return Some(crate::effect::Effect::new(
            crate::effects::PayManaEffect::new(
                mana_cost.clone(),
                crate::target::ChooseSpec::SourceController,
            ),
        ));
    }
    if let Some(effect) = cost.effect_ref() {
        return Some(effect.clone());
    }
    None
}

pub(crate) fn total_cost_to_payment_effects(
    total_cost: &crate::cost::TotalCost,
) -> Vec<crate::effect::Effect> {
    total_cost
        .costs()
        .iter()
        .map(|cost| {
            cost_to_payment_effect(cost)
                .unwrap_or_else(|| panic!("unsupported cost component: {}", cost.display()))
        })
        .collect()
}

/// Recognize a plain, single-choice cost program. The selected mana component
/// belongs to the spell's total cost, not an independently funded effect payment.
/// More elaborate modal programs retain their normal effect execution path.
pub(crate) fn simple_modal_mana_cost_branches(
    cost: &crate::costs::Cost,
) -> Option<Vec<(String, Vec<crate::costs::Cost>)>> {
    let modal = cost
        .effect_ref()?
        .downcast_ref::<crate::effects::ChooseModeEffect>()?;
    // Effect's PartialEq intentionally returns false, even for a clone. Check
    // the choice policy independently of the effects retained in its branches.
    let mut policy = modal.clone();
    policy.modes.clear();
    policy.mode_point_costs.clear();
    if modal.mode_point_costs.iter().any(|points| *points != 1)
        || policy != crate::effects::ChooseModeEffect::choose_one(Vec::new())
    {
        return None;
    }
    let mut has_mana = false;
    let mut branches = Vec::new();
    for mode in &modal.modes {
        // Keep "reveal a ... card" together as one ordered nonmana cost.
        // The alternative mana branch must be funded on top of the base price.
        if let [select, reveal] = mode.effects.as_slice()
            && let Some(choice) = select.downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(reveal) = reveal.downcast_ref::<crate::effects::RevealTaggedEffect>()
            && choice.tag == reveal.tag
        {
            // CR 601.2a puts the proposed spell on the stack before
            // paying. A hand preflight must not let a matching spell
            // reveal itself while the legal action is still being built.
            let mut selection = choice.clone();
            if selection.filter.zone == Some(crate::zone::Zone::Hand) {
                selection.filter.other = true;
            }
            let ordered = crate::effect::Effect::new(
                crate::effects::SequenceEffect::new(vec![
                    crate::effect::Effect::new(selection),
                    mode.effects[1].clone(),
                ])
            );
            let component = crate::costs::Cost::try_effect(ordered).ok()?;
            branches.push((mode.source_text.clone(), vec![component]));
            continue;
        }
        // Multi-effect programs can carry ordered outcome dependencies. Leave
        // them intact until their payment contributions can preserve those facts.
        if mode.effects.len() != 1 {
            return None;
        }
        let mut components = Vec::new();
        for effect in &mode.effects {
            if let Some(payment) = effect.downcast_ref::<crate::effects::PayManaEffect>() {
                if payment.player
                    != crate::target::ChooseSpec::Player(crate::target::PlayerFilter::You)
                    || payment.x_value.is_some()
                    || payment.x_maximum.is_some()
                    || payment
                        .cost
                        .pips()
                        .iter()
                        .flatten()
                        .any(|symbol| matches!(symbol, crate::mana::ManaSymbol::X))
                {
                    return None;
                }
                has_mana = true;
                components.push(crate::costs::Cost::mana(payment.cost.clone()));
            } else {
                components.push(crate::costs::Cost::validated_effect(effect.clone()));
            }
        }
        branches.push((mode.source_text.clone(), components));
    }
    has_mana.then_some(branches)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cost_wrapper_tap() {
        let cost = Cost::tap();
        assert!(cost.requires_tap());
        assert!(!cost.is_mana_cost());
        assert_eq!(cost.display(), "{T}");
    }

    #[test]
    fn test_cost_wrapper_life() {
        let cost = Cost::life(2);
        assert!(!cost.requires_tap());
        assert!(!cost.is_mana_cost());
        assert_eq!(cost.display(), "Pay 2 life");
    }

    #[test]
    fn try_effect_accepts_cost_executable_effects() {
        let draw = Cost::try_effect(crate::effect::Effect::draw(1))
            .expect("draw action payments are used by cumulative upkeep");
        assert!(draw.effect_ref().is_some());

        let cost = Cost::try_effect(crate::effect::Effect::lose_life(2))
            .expect("lose-life effect should be usable as a cost");
        assert_eq!(cost.life_amount(), Some(2));

        let cost = Cost::try_effect(crate::effect::Effect::tap(
            crate::target::ChooseSpec::Source,
        ))
        .expect("tap effect should be usable as a cost");
        assert!(cost.effect_ref().is_some());

        let cost = Cost::try_effect(crate::effect::Effect::sacrifice(
            crate::filter::ObjectFilter::creature().you_control(),
            1,
        ))
        .expect("sacrifice effect should be usable as a cost");
        assert!(matches!(
            cost.processing_mode(),
            CostProcessingMode::SacrificeTarget { .. }
        ));
    }

    #[test]
    fn try_effect_rejects_non_cost_effects() {
        let err = Cost::try_effect(crate::effect::Effect::destroy(
            crate::target::ChooseSpec::Source,
        ))
        .expect_err("destroy effect should not be usable as a cost");
        assert!(err.contains("effect is not marked as cost-executable"));
    }

    #[test]
    fn try_effects_preserves_component_order_and_rejects_any_bad_effect() {
        let total = Cost::try_effects(vec![
            crate::effect::Effect::lose_life(2),
            crate::effect::Effect::sacrifice(
                crate::filter::ObjectFilter::creature().you_control(),
                1,
            ),
        ])
        .expect("all effects are cost-executable");
        assert_eq!(total.costs().len(), 2);
        assert_eq!(total.costs()[0].life_amount(), Some(2));
        assert!(matches!(
            total.costs()[1].processing_mode(),
            CostProcessingMode::SacrificeTarget { .. }
        ));

        let err = Cost::try_effects(vec![
            crate::effect::Effect::lose_life(2),
            crate::effect::Effect::destroy(crate::target::ChooseSpec::Source),
        ])
        .expect_err("one non-cost effect should reject the whole total cost");
        assert!(err.contains("effect is not marked as cost-executable"));
    }

    #[test]
    fn test_cost_wrapper_untap_is_effect_backed() {
        let cost = Cost::untap();
        assert!(cost.0.effect_ref().is_some());
        assert!(cost.requires_untap());
        assert_eq!(cost.display(), "{Q}");
    }

    #[test]
    fn test_cost_wrapper_clone() {
        let cost = Cost::tap();
        let cloned = cost.clone();
        assert_eq!(cloned.display(), "{T}");
    }

    #[test]
    fn test_total_cost_iteration() {
        use crate::cost::TotalCost;
        let total = TotalCost::from_costs(vec![Cost::tap(), Cost::life(2)]);
        let costs = total.costs();
        assert_eq!(costs.len(), 2);
        assert!(costs[0].requires_tap());
        assert_eq!(costs[1].display(), "Pay 2 life");
    }

    #[test]
    fn test_discard_cost_constructor_is_effect_backed() {
        let cost = Cost::discard(2, Some(crate::types::CardType::Creature));
        assert!(cost.0.effect_ref().is_some());
        match cost.processing_mode() {
            CostProcessingMode::DiscardCards { count, filter } => {
                assert_eq!(count, 2);
                assert_eq!(filter.card_types, vec![crate::types::CardType::Creature]);
            }
            other => panic!("expected discard processing mode, got {other:?}"),
        }
    }

    #[test]
    fn discard_cost_tags_discarded_card_for_cast_references() {
        let alice = crate::ids::PlayerId::from_index(0);
        let mut game = crate::game_state::GameState::new(vec!["Alice".to_string()], 20);
        let source_card =
            crate::card::CardBuilder::new(crate::ids::CardId::from_raw(9000), "Source")
                .card_types(vec![crate::types::CardType::Creature])
                .build();
        let source = game.create_object_from_card(&source_card, alice, crate::zone::Zone::Stack);
        let discarded_card =
            crate::card::CardBuilder::new(crate::ids::CardId::from_raw(9001), "Discarded Beast")
                .mana_cost(crate::mana::ManaCost::from_pips(vec![
                    vec![crate::mana::ManaSymbol::Generic(3)],
                    vec![crate::mana::ManaSymbol::Green],
                ]))
                .card_types(vec![crate::types::CardType::Creature])
                .build();
        game.create_object_from_card(&discarded_card, alice, crate::zone::Zone::Hand);

        let mut decision_maker = crate::decision::SelectFirstDecisionMaker;
        let mut ctx = CostContext::new(source, alice, &mut decision_maker);
        let cost = Cost::discard(1, Some(crate::types::CardType::Creature));

        cost.pay(&mut game, &mut ctx)
            .expect("discard cost should be payable");

        let tagged = ctx
            .tagged_objects
            .get(&crate::tag::TagKey::from("discarded_cost"))
            .expect("discard cost should tag the discarded card");
        assert_eq!(tagged.len(), 1);
        assert_eq!(tagged[0].name, "Discarded Beast");
        assert_eq!(
            tagged[0].mana_cost.as_ref().map(|cost| cost.mana_value()),
            Some(4)
        );
    }

    #[test]
    fn test_sacrifice_cost_constructor_is_effect_backed() {
        let cost = Cost::sacrifice(crate::filter::ObjectFilter::creature().you_control());
        assert!(cost.0.effect_ref().is_some());
        match cost.processing_mode() {
            CostProcessingMode::SacrificeTarget { .. } => {}
            other => panic!("expected sacrifice processing mode, got {other:?}"),
        }
    }

    #[test]
    fn test_discard_source_cost_constructor_uses_generic_discard_effect() {
        let cost = Cost::discard_source();
        let effect = cost
            .0
            .effect_ref()
            .expect("effect-backed discard source cost");
        let discard = effect
            .downcast_ref::<crate::effects::DiscardEffect>()
            .expect("generic discard effect");
        assert!(discard
            .card_filter
            .as_ref()
            .is_some_and(|filter| filter.source && filter.zone == Some(crate::zone::Zone::Hand)));
        assert!(matches!(
            cost.processing_mode(),
            CostProcessingMode::Immediate
        ));
    }

    #[test]
    fn test_exile_cost_constructors_use_generic_exile_effect() {
        let hand_cost = Cost::exile_from_hand(
            1,
            Some(crate::color::ColorSet::from(crate::color::Color::Blue)),
        );
        let hand_effect = hand_cost
            .0
            .effect_ref()
            .expect("effect-backed exile-from-hand cost");
        let hand_exile = hand_effect
            .downcast_ref::<crate::effects::ExileEffect>()
            .expect("generic exile effect");
        assert!(matches!(
            hand_cost.processing_mode(),
            CostProcessingMode::ExileFromHand { count: 1, .. }
        ));
        assert!(matches!(
            hand_exile.spec.base(),
            crate::target::ChooseSpec::Object(filter)
                if filter.zone == Some(crate::zone::Zone::Hand)
        ));

        let graveyard_cost = Cost::exile_from_graveyard(2, Some(crate::types::CardType::Instant));
        let graveyard_effect = graveyard_cost
            .0
            .effect_ref()
            .expect("effect-backed exile-from-graveyard cost");
        let graveyard_exile = graveyard_effect
            .downcast_ref::<crate::effects::ExileEffect>()
            .expect("generic exile effect");
        assert!(matches!(
            graveyard_cost.processing_mode(),
            CostProcessingMode::ExileFromGraveyard { count: 2, .. }
        ));
        assert!(matches!(
            graveyard_exile.spec.base(),
            crate::target::ChooseSpec::Object(filter)
                if filter.zone == Some(crate::zone::Zone::Graveyard)
        ));
    }

    #[test]
    fn test_remove_any_counters_among_effect_ref_survives_trait_object() {
        let cost = Cost::effect(crate::effects::RemoveAnyCountersAmongEffect::new(
            3,
            crate::filter::ObjectFilter::creature().you_control(),
        ));
        assert!(
            cost.effect_ref().is_some_and(|effect| effect
                .downcast_ref::<crate::effects::RemoveAnyCountersAmongEffect>()
                .is_some()),
            "effect-backed remove-counters-among ref should survive Cost trait-object wrapping"
        );
    }
}

/// Cards available for a selected discard cost. The source cannot pay a selected
/// discard: source-only costs use the immediate payment path instead.
pub(crate) fn legal_discard_cost_cards(
    game: &crate::game_state::GameState,
    player: crate::ids::PlayerId,
    source: crate::ids::ObjectId,
    filter: &crate::filter::ObjectFilter,
) -> Vec<crate::ids::ObjectId> {
    let ctx = crate::filter::FilterContext::new(player).with_source(source);
    legal_discard_cost_cards_with_filter_context(game, player, source, filter, &ctx, true)
}

/// Eligible selected-discard subjects, using the actual payment input scope.
fn legal_discard_cost_cards_with_filter_context(
    game: &crate::game_state::GameState,
    player: crate::ids::PlayerId,
    source: crate::ids::ObjectId,
    filter: &crate::filter::ObjectFilter,
    ctx: &crate::filter::FilterContext,
    exclude_source: bool,
) -> Vec<crate::ids::ObjectId> {
    use crate::filter::ObjectFilterExt;
    let hand: Vec<crate::ids::ObjectId> = game
        .player(player)
        .map(|p| p.hand.iter().copied().collect())
        .unwrap_or_default();
    // Peers holding hidden-card placeholders cannot evaluate the filter; keep
    // them payable so the owner's real choice replays on every peer. The
    // discarded card is opened (it becomes public) and then checked.
    let placeholders = if game.hand_choice_depends_on_hidden_identity(filter, hand.iter().copied())
    {
        game.hidden_hand_placeholder_candidates(filter, ctx, hand.iter().copied())
    } else {
        Vec::new()
    };
    hand.into_iter()
        .filter(|id| {
            (!exclude_source || *id != source)
                && (placeholders.contains(id)
                    || game
                        .object(*id)
                        .is_some_and(|object| filter.matches(object, ctx, game)))
        })
        .collect()
}

/// Selected discard payment and affordability use the same eligible set.
/// Entry replacements cannot choose any member of their simultaneous entry
/// batch to change zones (CR 614.13a), even while it remains in hand.
pub(crate) fn legal_discard_cost_cards_in_context(
    game: &crate::game_state::GameState,
    ctx: &crate::costs::CostContext<'_>,
    filter: &crate::filter::ObjectFilter,
) -> Vec<crate::ids::ObjectId> {
    let bindings = ctx.execution_bindings();
    let mut decision_maker = crate::decision::SelectFirstDecisionMaker;
    let execution = bindings.execution_context(&mut decision_maker);
    legal_discard_cost_cards_with_filter_context(
        game,
        ctx.payer,
        ctx.source,
        filter,
        &execution.filter_context(game),
        ctx.reason == crate::costs::PaymentReason::CastSpell,
    )
    .into_iter()
    .filter(|id| !ctx.replacement.entry_reserved_objects.contains(id))
    .collect()
}

#[cfg(test)]
mod retained_cost_model_tests {
    use super::*;

    #[test]
    fn retained_cost_model_preserves_clone_and_rejects_replaced_payer() {
        let cost = Cost::from_model(ironsmith_core::Cost::Tap).expect("tap model lowers");
        let before = format!("{:?}", Cost::tap());
        assert!(matches!(
            cost.compiled_model(),
            Some(ironsmith_core::Cost::Tap)
        ));
        assert_eq!(
            format!("{cost:?}"),
            before,
            "transport data cannot change runtime introspection"
        );
        let mut changed = cost.clone();
        assert!(matches!(
            changed.compiled_model(),
            Some(ironsmith_core::Cost::Tap)
        ));
        changed.0 = Cost::life(2).0;
        assert!(
            changed.compiled_model().is_none(),
            "old tap model cannot restore a life payer"
        );
        assert!(matches!(
            cost.compiled_model(),
            Some(ironsmith_core::Cost::Tap)
        ));
        assert!(
            matches!(
                Cost::life(2).compiled_model(),
                Some(ironsmith_core::Cost::Life(crate::effect::Value::Fixed(2)))
            ),
            "standard native life payer retains exact semantic model"
        );
    }
}
