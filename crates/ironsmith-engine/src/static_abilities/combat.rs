//! Combat-related static abilities.
//!
//! These abilities modify combat rules like blocking restrictions,
//! attack requirements, etc.

use super::{AttackTaxTargetKind, StaticAbilityId, StaticAbilityKind};
use crate::decision::DecisionMaker;
use crate::effect::Restriction;
use crate::effect::RestrictionExt as _;
use crate::effects::EffectExecutor;
use crate::events::{EventKind, KeywordActionEvent, KeywordActionKind};
use crate::filter::ObjectFilterExt as _;
use crate::game_state::{CantEffectTracker, GameState};
use crate::ids::{ObjectId, PlayerId};
use crate::object::CounterType;
use crate::snapshot::ObjectSnapshot;
use crate::target::ObjectFilter;
use crate::triggers::{TriggerEvent, TriggeredAbilityEntry};
use crate::types::Subtype;
use crate::zone::Zone;

/// A reusable cost imposed on each matching attacker against this controller.
#[derive(Debug, Clone, PartialEq)]
pub struct AttackCost {
    attackers: ObjectFilter,
    covers_planeswalkers: bool,
    cost: crate::cost::TotalCost,
    display_text: String,
    /// Only attacks on the controller's planeswalkers are taxed (Onakke
    /// Oathkeeper); attacks on the player are free (CR 508.1g-h).
    planeswalkers_only: bool,
}

impl AttackCost {
    pub fn new(
        attackers: ObjectFilter,
        covers_planeswalkers: bool,
        cost: crate::cost::TotalCost,
        display: impl Into<String>,
    ) -> Self {
        Self {
            attackers,
            covers_planeswalkers,
            cost,
            display_text: display.into(),
            planeswalkers_only: false,
        }
    }
    /// Limit the tax to attacks on the controller's planeswalkers.
    pub fn with_planeswalkers_only(mut self, planeswalkers_only: bool) -> Self {
        self.planeswalkers_only = planeswalkers_only;
        if planeswalkers_only {
            self.covers_planeswalkers = true;
        }
        self
    }
    pub fn planeswalkers_only(&self) -> bool {
        self.planeswalkers_only
    }
    pub fn attackers(&self) -> &ObjectFilter {
        &self.attackers
    }
    pub fn covers_planeswalkers(&self) -> bool {
        self.covers_planeswalkers
    }
    pub fn cost(&self) -> &crate::cost::TotalCost {
        &self.cost
    }
}

impl StaticAbilityKind for AttackCost {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::AttackCost
    }
    fn display(&self) -> String {
        self.display_text.clone()
    }
    fn attack_cost_model(&self) -> Option<&AttackCost> {
        Some(self)
    }
    fn attack_cost_for_declaration(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        attacker: ObjectId,
        target: AttackTaxTargetKind,
    ) -> Option<crate::cost::TotalCost> {
        let taxed = match target {
            AttackTaxTargetKind::Player => !self.planeswalkers_only,
            AttackTaxTargetKind::Planeswalker => self.covers_planeswalkers,
            _ => false,
        };
        if !taxed {
            return None;
        }
        let object = game.object(attacker)?;
        let ctx = game.filter_context_for(controller, Some(source));
        self.attackers
            .matches(object, &ctx, game)
            .then(|| self.cost.clone())
    }
    fn materialize_resolution_values(
        &self,
        game: &GameState,
        ctx: &mut crate::effects::ExecutionContext<'_>,
    ) -> Result<Option<super::StaticAbility>, crate::effects::ExecutionError> {
        let cost = self
            .cost
            .clone()
            .try_map(|component| {
                let Some(dynamic) = component.dynamic_mana_cost_ref() else {
                    return Ok(component);
                };
                crate::special_actions::resolve_dynamic_mana_cost(game, dynamic, ctx)
                    .map(crate::costs::Cost::mana)
            })
            .map_err(|error| {
                crate::effects::ExecutionError::UnresolvableValue(error.to_string())
            })?;
        Ok(Some(super::StaticAbility::new(
            Self::new(
                self.attackers.clone(),
                self.covers_planeswalkers,
                cost,
                self.display_text.clone(),
            )
            .with_planeswalkers_only(self.planeswalkers_only),
        )))
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ImposedAttackCost {
    pub payer: PlayerId,
    /// The attacking creature this cost is charged for.
    pub attacker: ObjectId,
    pub source: ObjectId,
    pub controller: PlayerId,
    pub cost: crate::cost::TotalCost,
    pub display: String,
}

impl ImposedAttackCost {
    pub fn resolved_cost(
        &self,
        game: &GameState,
    ) -> Result<crate::cost::TotalCost, crate::cost::CostPaymentError> {
        let mut ctx = crate::effects::ExecutionContext::new_default(self.source, self.controller);
        // A cost whose amount reads "that creature" (Nils) reads the attacker.
        if let Some(attacker) = game.object(self.attacker) {
            ctx.set_tagged_objects(
                ironsmith_core::TAXED_ATTACKER_TAG,
                vec![
                    crate::snapshot::ObjectSnapshot::from_object_with_calculated_characteristics(
                        attacker, game,
                    ),
                ],
            );
        }
        self.cost.clone().try_map(|component| {
            let Some(dynamic) = component.dynamic_mana_cost_ref() else {
                return Ok(component);
            };
            crate::special_actions::resolve_dynamic_mana_cost(game, dynamic, &mut ctx)
                .map(crate::costs::Cost::mana)
        })
    }
}

/// Total the defender's generic taxes from permanents and resolving effects.
/// Preview reads abilities from its derived view. Declaration reads them with
/// the continuous effects captured for that declaration.
pub(crate) fn generic_attack_tax_against_defender(
    game: &GameState,
    attacker: ObjectId,
    defending_player: PlayerId,
    target_kind: AttackTaxTargetKind,
    abilities_for: impl Fn(&crate::object::Object) -> Vec<super::StaticAbility>,
) -> u32 {
    let mut tax = 0u32;

    for &object_id in &game.battlefield {
        let Some(object) = game.object(object_id) else {
            continue;
        };
        if game.is_phased_out(object_id) || game.controller_of(object) != defending_player
            || !game.object_is_within_range(defending_player, attacker, Some(object_id))
        {
            continue;
        }

        for ability in abilities_for(object) {
            if !ability.generic_attack_tax_applies_to(target_kind) {
                continue;
            }
            if let Some(per_attacker_tax) = ability.generic_attack_tax_per_attacker_against_you(
                game,
                object_id,
                defending_player,
            ) {
                tax = tax.saturating_add(per_attacker_tax);
            }
        }
    }

    for restriction in &game.effect_store.restriction_effects {
        let Restriction::AttackYouUnlessControllerPaysPerAttacker(amount, covers_planeswalkers) =
            &restriction.restriction
        else {
            continue;
        };
        let applies = target_kind == AttackTaxTargetKind::Player
            || (*covers_planeswalkers && target_kind == AttackTaxTargetKind::Planeswalker);
        if applies && restriction.controller == defending_player
            && game.object_is_within_range(restriction.controller, attacker, Some(restriction.source))
            && restriction.is_active(game, game.turn.turn_number)
        {
            tax = tax.saturating_add(*amount);
        }
    }

    tax
}

/// The same imposed costs feed legality previews and declaration payment.
pub(crate) fn imposed_attack_costs_for_target(
    game: &GameState,
    attacker: ObjectId,
    target: &crate::combat_state::AttackTarget,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> Vec<ImposedAttackCost> {
    let Some(defender) = crate::combat_state::defending_player_for_attack_target(game, target)
    else {
        return Vec::new();
    };
    let Some(attacker) = game.object(attacker) else {
        return Vec::new();
    };
    let payer = game.controller_of(attacker);
    let mut costs = Vec::new();
    for &source in &game.battlefield {
        let Some(object) = game.object(source) else {
            continue;
        };
        let controller = game.controller_of(object);
        if game.is_phased_out(source)
            || !game.object_is_within_range(controller, attacker.id, Some(source))
        {
            continue;
        }
        let calculated = view.calculated_characteristics_arc(source);
        let fallback;
        let abilities: &[super::StaticAbility] = match &calculated {
            Some(chars) => &chars.static_abilities,
            None => {
                fallback = object
                    .abilities
                    .iter()
                    .filter_map(|ability| match &ability.kind {
                        crate::ability::AbilityKind::Static(ability) => Some(ability.clone()),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                &fallback
            }
        };
        for ability in abilities {
            // CR 508.1d/h: costs the attacker itself carries ("this creature
            // can't attack ... unless you pay ..."), whatever it attacks and
            // whoever controls the imposing permanent.
            if let Some(cost) =
                ability.self_attack_cost_for_declaration(game, source, controller, attacker.id)
            {
                costs.push(ImposedAttackCost {
                    payer,
                    attacker: attacker.id,
                    source,
                    controller,
                    cost,
                    display: ability.display(),
                });
            }
            if controller != defender {
                continue;
            }
            if let Some(cost) = ability.attack_cost_for_declaration(
                game,
                source,
                controller,
                attacker.id,
                AttackTaxTargetKind::from(target),
            ) {
                costs.push(ImposedAttackCost {
                    payer,
                    attacker: attacker.id,
                    source,
                    controller,
                    cost,
                    display: ability.display(),
                });
            }
        }
    }
    costs.extend(resolved_effect_attack_taxes(game, attacker, payer, defender, target));
    costs
}

/// CR 508.1g-h, 611.2a: attack taxes created by resolving spells and
/// abilities (War Tax, Sivitri) last for their stated duration whether or not
/// their source is still on the battlefield, so they live in the restriction
/// store rather than on a permanent.
fn resolved_effect_attack_taxes(
    game: &GameState,
    attacker: &crate::object::Object,
    payer: PlayerId,
    defender: PlayerId,
    target: &crate::combat_state::AttackTarget,
) -> Vec<ImposedAttackCost> {
    let target_is_player = matches!(target, crate::combat_state::AttackTarget::Player(_));
    let target_is_planeswalker =
        matches!(target, crate::combat_state::AttackTarget::Planeswalker(_));
    let mut costs = Vec::new();
    for restriction in &game.effect_store.restriction_effects {
        let Restriction::AttackTax(rule) = &restriction.restriction else {
            continue;
        };
        if !restriction.is_active(game, game.turn.turn_number)
            || !rule.taxes_attack(
                restriction.controller,
                defender,
                target_is_player,
                target_is_planeswalker,
            )
        {
            continue;
        }
        let filter_ctx = game.filter_context_for(restriction.controller, Some(restriction.source));
        if !rule.attackers.matches(attacker, &filter_ctx, game) {
            continue;
        }
        let mana = match &rule.mana_per_attacker {
            crate::effect::Value::Fixed(amount) => u32::try_from(*amount).unwrap_or(0),
            other => {
                let ctx = crate::effects::ExecutionContext::new_default(
                    restriction.source,
                    restriction.controller,
                );
                crate::effects::helpers::resolve_value(game, other, &ctx)
                    .ok()
                    .and_then(|amount| u32::try_from(amount).ok())
                    .unwrap_or(0)
            }
        };
        let mut components = Vec::new();
        // A resolved mana tax with X = 0 is still a payment the attacking
        // player may decline (CR 118.5, 508.1d). Life-only taxes have no
        // accompanying mana component.
        if mana > 0 || rule.life_per_attacker == 0 {
            components.push(crate::costs::Cost::mana(crate::mana::ManaCost::from_generic(mana)));
        }
        if rule.life_per_attacker > 0 {
            components.push(crate::costs::Cost::life(rule.life_per_attacker));
        }
        if components.is_empty() {
            continue;
        }
        costs.push(ImposedAttackCost {
            payer,
            attacker: attacker.id,
            source: restriction.source,
            controller: restriction.controller,
            cost: crate::cost::TotalCost::from_costs(components),
            display: "Attack tax".into(),
        });
    }
    costs
}

pub(crate) fn combat_cost_requires_payment(cost: &crate::cost::TotalCost) -> bool {
    // CR 118.5: even a represented {0} payment requires acknowledgment.
    // CR 508.1d does not force that payment to satisfy an attack requirement.
    !cost.is_free()
}

/// A reusable CR 509.1d cost imposed on matching blocker-attacker pairs.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockCost {
    blockers: ObjectFilter,
    blocker_is_attached_to_source: bool,
    attackers: ObjectFilter,
    cost: crate::cost::TotalCost,
    display_text: String,
    /// "can't attack or block unless ...": the blocker-side creature pays the
    /// same cost to attack (CR 508.1d/h).
    also_attack_cost: bool,
    /// "can't attack unless ...": there is no blocking half at all.
    attack_only: bool,
}

impl BlockCost {
    pub fn new(
        blockers: ObjectFilter,
        attackers: ObjectFilter,
        cost: crate::cost::TotalCost,
        display: impl Into<String>,
    ) -> Self {
        Self {
            blockers,
            blocker_is_attached_to_source: false,
            attackers,
            cost,
            display_text: display.into(),
            also_attack_cost: false,
            attack_only: false,
        }
    }

    /// Also charge this cost when the blocker-side creature attacks.
    pub fn also_attacking(mut self, also_attack_cost: bool) -> Self {
        self.also_attack_cost = also_attack_cost;
        self
    }

    /// Charge this cost only when that creature attacks, never to block.
    pub fn attack_only(mut self, attack_only: bool) -> Self {
        self.attack_only = attack_only;
        if attack_only {
            self.also_attack_cost = true;
        }
        self
    }

    pub fn attached(
        blockers: ObjectFilter,
        attackers: ObjectFilter,
        cost: crate::cost::TotalCost,
        display: impl Into<String>,
    ) -> Self {
        Self {
            blockers,
            blocker_is_attached_to_source: true,
            attackers,
            cost,
            display_text: display.into(),
            also_attack_cost: false,
            attack_only: false,
        }
    }

    pub fn blockers(&self) -> &ObjectFilter {
        &self.blockers
    }

    pub fn attackers(&self) -> &ObjectFilter {
        &self.attackers
    }

    pub fn cost(&self) -> &crate::cost::TotalCost {
        &self.cost
    }

    pub fn is_attached_to_source(&self) -> bool {
        self.blocker_is_attached_to_source
    }
}

impl StaticAbilityKind for BlockCost {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::BlockCost
    }

    fn display(&self) -> String {
        self.display_text.clone()
    }

    fn block_cost_model(&self) -> Option<&BlockCost> {
        Some(self)
    }

    fn block_cost_for_declaration(
        &self,
        game: &GameState,
        ability_source: ObjectId,
        ability_controller: PlayerId,
        blocker: ObjectId,
        attacker: ObjectId,
    ) -> Option<crate::cost::TotalCost> {
        if self.attack_only {
            return None;
        }
        let opponents = game
            .players
            .iter()
            .filter(|player| player.id != ability_controller && player.is_in_game())
            .map(|player| player.id)
            .collect();
        let filter_ctx = crate::filter::FilterContext::new(ability_controller)
            .with_source(ability_source)
            .with_active_player(game.turn.active_player)
            .with_opponents(opponents);
        let blocker = game.object(blocker)?;
        let attacker = game.object(attacker)?;
        let blocker_relation_matches = if self.blocker_is_attached_to_source {
            game.object(ability_source)
                .and_then(|source| source.attached_to)
                .and_then(crate::object::AttachmentTarget::object_id)
                == Some(blocker.id)
                && self.blockers.matches(blocker, &filter_ctx, game)
        } else {
            self.blockers.matches(blocker, &filter_ctx, game)
        };
        (blocker_relation_matches && self.attackers.matches(attacker, &filter_ctx, game))
            .then(|| self.cost.clone())
    }

    fn self_attack_cost_for_declaration(
        &self,
        game: &GameState,
        ability_source: ObjectId,
        ability_controller: PlayerId,
        attacker: ObjectId,
    ) -> Option<crate::cost::TotalCost> {
        if !self.also_attack_cost {
            return None;
        }
        let filter_ctx = game.filter_context_for(ability_controller, Some(ability_source));
        let attacker = game.object(attacker)?;
        let relation_matches = if self.blocker_is_attached_to_source {
            game.object(ability_source)
                .and_then(|source| source.attached_to)
                .and_then(crate::object::AttachmentTarget::object_id)
                == Some(attacker.id)
        } else {
            true
        };
        (relation_matches && self.blockers.matches(attacker, &filter_ctx, game))
            .then(|| self.cost.clone())
    }

    fn materialize_resolution_values(
        &self,
        game: &GameState,
        ctx: &mut crate::effects::ExecutionContext<'_>,
    ) -> Result<Option<super::StaticAbility>, crate::effects::ExecutionError> {
        let cost = self
            .cost
            .clone()
            .try_map(|component| {
                let Some(dynamic) = component.dynamic_mana_cost_ref() else {
                    return Ok(component);
                };
                crate::special_actions::resolve_dynamic_mana_cost(game, dynamic, ctx)
                    .map(crate::costs::Cost::mana)
            })
            .map_err(|error| {
                crate::effects::ExecutionError::UnresolvableValue(error.to_string())
            })?;
        let materialized = if self.blocker_is_attached_to_source {
            BlockCost::attached(
                self.blockers.clone(),
                self.attackers.clone(),
                cost,
                self.display_text.clone(),
            )
        } else {
            BlockCost::new(
                self.blockers.clone(),
                self.attackers.clone(),
                cost,
                self.display_text.clone(),
            )
        }
        .also_attacking(self.also_attack_cost)
        .attack_only(self.attack_only);
        Ok(Some(super::StaticAbility::new(materialized)))
    }
}

/// Macro to define simple combat abilities.
macro_rules! define_combat_ability {
    ($name:ident, $id:ident, $display:expr) => {
        define_combat_ability!($name, $id, $display, None);
    };
    ($name:ident, $id:ident, $display:expr, $rule:expr) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
        pub struct $name;

        impl StaticAbilityKind for $name {
            fn id(&self) -> StaticAbilityId {
                StaticAbilityId::$id
            }

            fn canonical_model(&self) -> Option<super::CompiledStaticAbility> {
                Some(super::CompiledStaticAbility {
                    id: Some(StaticAbilityId::$id),
                    label: $display.to_owned(),
                    payload: ironsmith_core::StaticAbilityPayload::None,
                })
            }

            fn may_generate_continuous_effects(&self) -> bool {
                false
            }

            fn display(&self) -> String {
                $display.to_string()
            }

            fn recipient_rule(&self) -> Option<super::RecipientRule> {
                $rule
            }
        }
    };
}

/// Can't be blocked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Unblockable;

impl StaticAbilityKind for Unblockable {
    fn compiled_model(&self) -> Option<&super::CompiledStaticAbility> {
        static MODEL: std::sync::LazyLock<super::CompiledStaticAbility> =
            std::sync::LazyLock::new(|| super::CompiledStaticAbility {
                id: Some(StaticAbilityId::Unblockable),
                label: "Can't be blocked".to_owned(),
                payload: ironsmith_core::StaticAbilityPayload::None,
            });
        Some(&MODEL)
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::Unblockable
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        Some(super::RecipientRule::uniform("can't be blocked"))
    }

    fn is_unblockable(&self) -> bool {
        true
    }

    fn apply_restrictions(&self, game: &mut GameState, source: ObjectId, _controller: PlayerId) {
        let mut tracker = CantEffectTracker::default();
        Restriction::be_blocked(ObjectFilter::specific(source)).apply(
            game,
            &mut tracker,
            _controller,
            Some(source),
            None,
        );
        game.effect_store.cant_effects.merge(tracker);
    }
}

/// Can't be blocked except by creatures with flying or reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FlyingRestriction;

impl StaticAbilityKind for FlyingRestriction {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::FlyingRestriction
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        Some(super::RecipientRule::uniform("can't be blocked except by creatures with flying or reach"))
    }

    fn grants_evasion(&self) -> bool {
        true
    }
}

/// Can't be blocked except by creatures with flying.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FlyingOnlyRestriction;

impl StaticAbilityKind for FlyingOnlyRestriction {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::FlyingOnlyRestriction
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        Some(super::RecipientRule::uniform("can't be blocked except by creatures with flying"))
    }

    fn grants_evasion(&self) -> bool {
        true
    }
}

/// Can block creatures with flying.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CanBlockFlying;

impl StaticAbilityKind for CanBlockFlying {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CanBlockFlying
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        Some(super::RecipientRule::uniform("can block creatures with flying"))
    }
}

/// Can block only creatures with flying.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CanBlockOnlyFlying;

impl StaticAbilityKind for CanBlockOnlyFlying {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CanBlockOnlyFlying
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        Some(super::RecipientRule::uniform("can block only creatures with flying"))
    }
}

/// "This creature can block creatures with landwalk abilities as though they
/// didn't have those abilities" (Street Savvy): only this blocker ignores
/// the attackers' landwalk evasion (CR 702.14).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CanBlockAsThoughNoLandwalk;

impl StaticAbilityKind for CanBlockAsThoughNoLandwalk {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CanBlockAsThoughNoLandwalk
    }

    fn display(&self) -> String {
        "This creature can block creatures with landwalk abilities as though they didn't have those abilities".to_string()
    }

    /// The rule names whatever creature has it.
    fn recipient_reading(&self, recipient: &str, _singular: bool) -> Option<super::RecipientReading> {
        Some(super::RecipientReading {
            sentence: format!("{recipient} {}", "can block creatures with landwalk abilities as though they didn't have those abilities"),
            subject_led: true,
        })
    }
}

/// "This creature can block as though it were untapped" (Masako the
/// Humorless grants it to tapped creatures): being tapped doesn't stop it
/// from being declared as a blocker (CR 509.1a); it stays tapped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CanBlockAsThoughUntapped;

impl StaticAbilityKind for CanBlockAsThoughUntapped {
    fn canonical_model(&self) -> Option<crate::static_abilities::CompiledStaticAbility> {
        Some(crate::static_abilities::CompiledStaticAbility::can_block_as_though_untapped())
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CanBlockAsThoughUntapped
    }

    fn display(&self) -> String {
        "This creature can block as though it were untapped".to_string()
    }

    /// The rule names whatever creature has it.
    fn recipient_reading(&self, recipient: &str, singular: bool) -> Option<super::RecipientReading> {
        Some(super::RecipientReading {
            sentence: format!("{recipient} {}", if singular { "can block as though it were untapped" } else { "can block as though they were untapped" }),
            subject_led: true,
        })
    }
}

/// This creature can block an attacker with shadow by ignoring only the
/// attacker's shadow evasion restriction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CanBlockAsThoughNoShadow;

impl StaticAbilityKind for CanBlockAsThoughNoShadow {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CanBlockAsThoughNoShadow
    }

    fn display(&self) -> String {
        "This creature can block creatures with shadow as though they didn't have shadow"
            .to_string()
    }

    /// The rule names whatever creature has it.
    fn recipient_reading(&self, recipient: &str, _singular: bool) -> Option<super::RecipientReading> {
        Some(super::RecipientReading {
            sentence: format!(
                "{recipient} can block creatures with shadow as though they didn't have shadow"
            ),
            subject_led: true,
        })
    }

    fn blocks_as_though_no_shadow(&self) -> bool {
        true
    }
}

/// Can block creatures with a subtype as though this creature had reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanBlockSubtypeAsThoughReach {
    subtype: Subtype,
}

impl CanBlockSubtypeAsThoughReach {
    pub fn new(subtype: Subtype) -> Self {
        Self { subtype }
    }

    fn plural_subtype(&self) -> String {
        let subtype = self.subtype.to_string();
        if subtype.ends_with('s') {
            subtype
        } else {
            format!("{subtype}s")
        }
    }
}

impl StaticAbilityKind for CanBlockSubtypeAsThoughReach {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CanBlockFlying
    }

    fn display(&self) -> String {
        format!(
            "This creature can block {} as though it had reach",
            self.plural_subtype()
        )
    }

    fn can_block_as_though_reach_subtype(&self) -> Option<Subtype> {
        Some(self.subtype)
    }
}

/// "You may exert this creature as it attacks. When you do, ..."
#[derive(Debug, Clone, PartialEq)]
pub struct ExertAttack {
    pub only_if_not_exerted_this_turn: bool,
    pub linked_trigger: Option<crate::ability::TriggeredAbility>,
    pub display_text: String,
}

impl ExertAttack {
    pub fn new(
        only_if_not_exerted_this_turn: bool,
        linked_trigger: Option<crate::ability::TriggeredAbility>,
        display_text: impl Into<String>,
    ) -> Self {
        Self {
            only_if_not_exerted_this_turn,
            linked_trigger,
            display_text: display_text.into(),
        }
    }

    fn is_available(&self, game: &GameState, source: ObjectId) -> bool {
        !self.only_if_not_exerted_this_turn || !game.object_exerted_this_turn(source)
    }
}

impl StaticAbilityKind for ExertAttack {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ExertAttack
    }

    fn display(&self) -> String {
        self.display_text.clone()
    }

    fn optional_attack_cost_prompt(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        _attacking_creatures: &[ObjectId],
    ) -> Option<crate::decisions::context::DecisionContext> {
        if !self.is_available(game, source) {
            return None;
        }
        let source_name = game.object(source).map(|object| object.name.to_string())?;
        Some(crate::decisions::context::DecisionContext::Boolean(
            crate::decisions::context::BooleanContext::new(
                controller,
                Some(source),
                "Exert this creature as it attacks",
            )
            .with_source_name(source_name)
            .with_consequence_text("It won't untap during your next untap step."),
        ))
    }

    fn pay_optional_attack_cost(
        &self,
        game: &mut GameState,
        source: ObjectId,
        controller: PlayerId,
        _attacking_creatures: &[ObjectId],
        trigger_queue: &mut crate::triggers::TriggerQueue,
        decision_maker: &mut dyn crate::decision::DecisionMaker,
    ) -> Option<Result<(), String>> {
        if !self.is_available(game, source) {
            return Some(Ok(()));
        }
        let crate::decisions::context::DecisionContext::Boolean(prompt) =
            self.optional_attack_cost_prompt(game, source, controller, &[])?
        else {
            return Some(Err(
                "Exert cost produced the wrong decision type".to_string()
            ));
        };
        if !decision_maker.decide_boolean(game, &prompt) {
            return Some(Ok(()));
        }

        let event_provenance = game
            .provenance_graph_mut()
            .alloc_root_event(EventKind::KeywordAction);
        let mut ctx = crate::effects::ExecutionContext::new_default(source, controller)
            .with_cause(crate::events::cause::EventCause::from_cost(
                source, controller,
            ))
            .with_provenance(event_provenance);
        let outcome = crate::effects::ExertCostEffect::new("Exert this creature")
            .execute(game, &mut ctx)
            .map_err(|err| format!("{err:?}"));

        Some(outcome.and_then(|outcome| {
            let exert_event = outcome
                .events
                .iter()
                .find(|event| event.downcast::<KeywordActionEvent>().is_some())
                .cloned()
                .ok_or_else(|| "Exert cost didn't emit a keyword action event".to_string())?;

            for event in outcome.events {
                game.queue_trigger_event(event_provenance, event);
            }

            if let Some(linked_trigger) = &self.linked_trigger {
                let Some(source_object) = game.object(source) else {
                    return Err("Exert source left the battlefield".to_string());
                };
                trigger_queue.add(TriggeredAbilityEntry {
                    linked_exile_owner: None,
                    source_number_owner: None,
                    source,
                    controller,
                    x_value: source_object.x_value,
                    event_value_amount: None,
                    ability: linked_trigger.clone(),
                    triggering_event: exert_event,
                    source_stable_id: source_object.stable_id,
                    source_name: source_object.name.to_string(),
                    source_snapshot: None,
                    tagged_objects: Default::default(),
                    source_kind: crate::triggers::TriggeredAbilitySourceKind::Object,
                    trigger_identity: crate::triggers::compute_trigger_identity(linked_trigger),
                });
            }

            Ok(())
        }))
    }
}

/// Enlist's optional tap cost and its linked power-boost trigger (CR 702.154).
#[derive(Debug, Clone, PartialEq)]
pub struct EnlistAttack {
    pub descriptive: bool,
    pub linked_trigger: crate::ability::TriggeredAbility,
    pub display_text: String,
}

impl EnlistAttack {
    pub fn new(
        linked_trigger: crate::ability::TriggeredAbility,
        display: impl Into<String>,
    ) -> Self {
        Self {
            descriptive: false,
            linked_trigger,
            display_text: display.into(),
        }
    }

    fn eligible_creatures(
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        attacking_creatures: &[ObjectId],
    ) -> Vec<ObjectId> {
        game.objects_in_zone(Zone::Battlefield)
            .into_iter()
            .filter(|candidate| {
                *candidate != source
                    && !attacking_creatures.contains(candidate)
                    && game.object(*candidate).is_some_and(|object| {
                        game.controller_of(object) == controller
                            && game.current_is_creature(*candidate)
                            && !game.is_tapped(*candidate)
                            && (!game.is_summoning_sick(*candidate)
                                || game.current_has_static_ability_id(
                                    *candidate,
                                    StaticAbilityId::Haste,
                                ))
                    })
            })
            .collect()
    }

    fn selection_context(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        attacking_creatures: &[ObjectId],
    ) -> crate::decisions::context::SelectObjectsContext {
        let candidates = Self::eligible_creatures(game, source, controller, attacking_creatures)
            .into_iter()
            .filter_map(|id| {
                game.object(id).map(|object| {
                    crate::decisions::context::SelectableObject::new(id, object.name.to_string())
                })
            })
            .collect();
        crate::decisions::context::SelectObjectsContext::new(
            controller,
            Some(source),
            if self.descriptive { "Choose up to one creature to tap for the attacking creature" } else { "Choose up to one creature to tap for enlist" },
            candidates,
            0,
            Some(1),
        )
    }
}

impl StaticAbilityKind for EnlistAttack {
    fn id(&self) -> StaticAbilityId {
        if self.descriptive { StaticAbilityId::KeywordMarker } else { StaticAbilityId::EnlistAttack }
    }

    fn display(&self) -> String {
        self.display_text.clone()
    }

    fn is_keyword(&self) -> bool {
        !self.descriptive
    }

    fn optional_attack_cost_prompt(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        attacking_creatures: &[ObjectId],
    ) -> Option<crate::decisions::context::DecisionContext> {
        let context = self.selection_context(game, source, controller, attacking_creatures);
        (!context.candidates.is_empty()).then_some(
            crate::decisions::context::DecisionContext::SelectObjects(context),
        )
    }

    fn pay_optional_attack_cost(
        &self,
        game: &mut GameState,
        source: ObjectId,
        controller: PlayerId,
        attacking_creatures: &[ObjectId],
        trigger_queue: &mut crate::triggers::TriggerQueue,
        decision_maker: &mut dyn crate::decision::DecisionMaker,
    ) -> Option<Result<(), String>> {
        let mut ctx = crate::effects::ExecutionContext::new(source, controller, decision_maker)
            .with_cause(crate::events::cause::EventCause::from_cost(
                source, controller,
            ));
        ctx.mana.payment_reason = Some(crate::costs::PaymentReason::Other);
        let completed = crate::effects::composition::execute_transaction(
            game,
            &mut ctx,
            || None,
            |game, ctx| {
                let prompt = self.selection_context(game, source, controller, attacking_creatures);
                let selected = ctx.decision_maker.decide_objects(game, &prompt);
                if ctx.decision_maker.awaiting_choice() || selected.is_empty() {
                    return Ok(None);
                }
                if selected.len() != 1
                    || !prompt.candidates.iter().any(|item| item.id == selected[0])
                {
                    return Err("Invalid creature selected for enlist".to_string());
                }

                let enlisted = selected[0];
                let source_object = game.object(source).cloned().ok_or_else(|| {
                    "Enlist source or chosen creature left the battlefield".to_string()
                })?;
                ctx.source_snapshot =
                    Some(ObjectSnapshot::from_object_with_calculated_characteristics(
                        &source_object,
                        game,
                    ));
                ctx.provenance = game
                    .provenance_graph_mut()
                    .alloc_root_event(EventKind::PermanentTapped);
                let taps = crate::effects::permanents::tap_cost_objects_with_outputs(
                    game,
                    ctx,
                    &[enlisted],
                )
                .map_err(|error| error.to_string())?;
                if ctx.decision_maker.awaiting_choice() {
                    return Ok(None);
                }
                let enlisted_snapshot = taps
                    .outcome
                    .affected_object_memory()
                    .and_then(|snapshots| snapshots.first())
                    .cloned()
                    .ok_or_else(|| {
                        "Enlist payment has no tapped creature observation".to_string()
                    })?;
                let tagged_objects = std::collections::HashMap::from([(
                    crate::tag::TagKey::from("enlisted_creature"),
                    vec![enlisted_snapshot],
                )]);
                let source_snapshot = ObjectSnapshot::from_object_with_calculated_characteristics(
                    &source_object,
                    game,
                );
                let (receipt, enlist_event) = if self.descriptive {
                    let tap_event = taps.outcome.events.first().cloned().ok_or_else(||
                        "Tap payment has no completed tap observation".to_string())?;
                    (taps, tap_event)
                } else {
                let enlist_provenance = game
                    .provenance_graph_mut()
                    .alloc_root_event(EventKind::KeywordAction);
                let combat_phase = game.turn_store.combat_phases_started_this_turn;
                let completion =
                    crate::effects::composition::publish_keyword_action_completion_receipt(
                        game,
                        ctx,
                        TriggerEvent::new_with_provenance(
                            KeywordActionEvent::new(
                                KeywordActionKind::Enlist,
                                controller,
                                source,
                                1,
                            )
                            .with_snapshot(Some(source_snapshot.clone()))
                            .with_object_tags(tagged_objects.clone())
                            .with_combat_phase(combat_phase),
                            enlist_provenance,
                        ),
                    )
                    .map_err(|error| error.to_string())?;
                if ctx.decision_maker.awaiting_choice() {
                    return Ok(None);
                }
                let enlist_event = completion.outcome.events.first().cloned().ok_or_else(|| {
                    "Enlist payment has no completed keyword observation".to_string()
                })?;
                let receipt = taps.append_batch_completion_outputs(completion);
                (receipt, enlist_event)
                };
                let linked_trigger = TriggeredAbilityEntry {
                    linked_exile_owner: None,
                    source_number_owner: None,
                    source,
                    controller,
                    x_value: source_object.x_value,
                    event_value_amount: None,
                    ability: self.linked_trigger.clone(),
                    triggering_event: enlist_event,
                    source_stable_id: source_object.stable_id,
                    source_name: source_object.name.to_string(),
                    source_snapshot: Some(source_snapshot),
                    tagged_objects,
                    source_kind: crate::triggers::TriggeredAbilitySourceKind::Object,
                    trigger_identity: crate::triggers::compute_trigger_identity(
                        &self.linked_trigger,
                    ),
                };
                Ok(Some((receipt, linked_trigger)))
            },
        );
        match completed {
            Ok(Some((receipt, linked_trigger))) => {
                for event in receipt.outcome.events {
                    game.queue_trigger_event(event.provenance(), event);
                }
                trigger_queue.add(linked_trigger);
                Some(Ok(()))
            }
            Ok(None) => Some(Ok(())),
            Err(error) => Some(Err(error)),
        }
    }
}

/// A live per-permanent blocking allowance, evaluated for the actual blocker.
#[derive(Debug, Clone, PartialEq)]
pub struct CanBlockAdditionalForEach {
    pub additional: u32,
    pub filter: ObjectFilter,
}

impl StaticAbilityKind for CanBlockAdditionalForEach {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CanBlockAdditionalForEach
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        let count = if self.additional == 1 {
            "an additional creature".to_string()
        } else {
            format!("{} additional creatures", self.additional)
        };
        Some(super::RecipientRule::uniform(format!(
            "can block {count} each combat for each {}",
            self.filter.description()
        )))
    }

    fn additional_blockable_attackers_for_source(
        &self,
        game: &GameState,
        source: ObjectId,
    ) -> Option<usize> {
        let controller = game.controller_of_id(source)?;
        let context = game.filter_context_for(controller, Some(source));
        let count = game
            .battlefield
            .iter()
            .filter(|id| {
                game.object(**id)
                    .is_some_and(|object| self.filter.matches(object, &context, game))
            })
            .count();
        Some(count.saturating_mul(self.additional as usize))
    }
}

/// "This creature can block an additional creature each combat."
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanBlockAdditionalCreatureEachCombat {
    pub additional: usize,
}

impl CanBlockAdditionalCreatureEachCombat {
    pub const fn new(additional: usize) -> Self {
        Self { additional }
    }
}

impl StaticAbilityKind for CanBlockAdditionalCreatureEachCombat {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CanBlockAdditionalCreatureEachCombat
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        Some(super::RecipientRule::uniform(if self.additional == 1 {
            "can block an additional creature each combat".to_string()
        } else {
            // "Can block an additional seven creatures each combat".
            let count = u32::try_from(self.additional)
                .ok()
                .and_then(ironsmith_core::cardinal_word)
                .unwrap_or_else(|| self.additional.to_string());
            format!("can block an additional {count} creatures each combat")
        }))
    }

    fn additional_blockable_attackers(&self) -> Option<usize> {
        Some(self.additional)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaxCreaturesCanAttackEachCombat {
    pub maximum: usize,
}

impl MaxCreaturesCanAttackEachCombat {
    pub const fn new(maximum: usize) -> Self {
        Self { maximum }
    }
}

impl StaticAbilityKind for MaxCreaturesCanAttackEachCombat {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::MaxCreaturesCanAttackEachCombat
    }

    fn display(&self) -> String {
        let noun = if self.maximum == 1 {
            "creature"
        } else {
            "creatures"
        };
        format!(
            "No more than {} {} can attack each combat",
            ironsmith_core::cardinal_word(self.maximum as u32)
                .unwrap_or_else(|| self.maximum.to_string()),
            noun
        )
    }

    fn max_creatures_can_attack_each_combat(&self) -> Option<usize> {
        Some(self.maximum)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaxCreaturesCanAttackYouEachCombat {
    pub maximum: usize,
}

impl MaxCreaturesCanAttackYouEachCombat {
    pub const fn new(maximum: usize) -> Self {
        Self { maximum }
    }
}

impl StaticAbilityKind for MaxCreaturesCanAttackYouEachCombat {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::MaxCreaturesCanAttackYouEachCombat
    }

    fn display(&self) -> String {
        let noun = if self.maximum == 1 {
            "creature"
        } else {
            "creatures"
        };
        format!(
            "No more than {} {} can attack you each combat",
            ironsmith_core::cardinal_word(self.maximum as u32)
                .unwrap_or_else(|| self.maximum.to_string()),
            noun
        )
    }

    fn max_creatures_can_attack_you_each_combat(&self) -> Option<usize> {
        Some(self.maximum)
    }
}

/// "No more than N creatures can attack this planeswalker each combat"
/// (The Eternal Wanderer, Tomik's grant): a cap on the attackers declared
/// against this permanent (CR 508.1c).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaxCreaturesCanAttackSourceEachCombat {
    pub maximum: usize,
}

impl MaxCreaturesCanAttackSourceEachCombat {
    pub const fn new(maximum: usize) -> Self {
        Self { maximum }
    }
}

impl StaticAbilityKind for MaxCreaturesCanAttackSourceEachCombat {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::MaxCreaturesCanAttackSourceEachCombat
    }

    fn display(&self) -> String {
        let noun = if self.maximum == 1 {
            "creature"
        } else {
            "creatures"
        };
        format!(
            "No more than {} {} can attack this planeswalker each combat",
            ironsmith_core::cardinal_word(self.maximum as u32)
                .unwrap_or_else(|| self.maximum.to_string()),
            noun
        )
    }

    fn max_creatures_can_attack_this_each_combat(&self) -> Option<usize> {
        Some(self.maximum)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaxCreaturesCanBlockEachCombat {
    pub maximum: usize,
}

impl MaxCreaturesCanBlockEachCombat {
    pub const fn new(maximum: usize) -> Self {
        Self { maximum }
    }
}

impl StaticAbilityKind for MaxCreaturesCanBlockEachCombat {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::MaxCreaturesCanBlockEachCombat
    }

    fn display(&self) -> String {
        let noun = if self.maximum == 1 {
            "creature"
        } else {
            "creatures"
        };
        format!(
            "No more than {} {} can block each combat",
            ironsmith_core::cardinal_word(self.maximum as u32)
                .unwrap_or_else(|| self.maximum.to_string()),
            noun
        )
    }

    fn max_creatures_can_block_each_combat(&self) -> Option<usize> {
        Some(self.maximum)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LandwalkKind {
    Subtype {
        subtype: crate::types::Subtype,
        snow: bool,
    },
    AnyLand,
    NonbasicLand,
    ArtifactLand,
    /// CR 702.14c legendary landwalk.
    LegendaryLand,
    /// CR 702.14c snow landwalk (any snow land).
    SnowLand,
    /// Landwalk of the land type chosen for the granting resolution;
    /// materialized to `Subtype` as that grant resolves.
    ChosenType { snow: bool },
    /// One landwalk per land type of the sacrificed cost land; expanded by
    /// the resolving grant.
    SacrificedLandTypes,
}

impl LandwalkKind {
    pub fn display(self) -> String {
        match self {
            Self::Subtype {
                subtype,
                snow: false,
            } => format!("{subtype}walk"),
            Self::Subtype {
                subtype,
                snow: true,
            } => format!("Snow {subtype}walk"),
            Self::AnyLand => "Landwalk".to_string(),
            Self::NonbasicLand => "Nonbasic landwalk".to_string(),
            Self::ArtifactLand => "Artifact landwalk".to_string(),
            Self::LegendaryLand => "Legendary landwalk".to_string(),
            Self::SnowLand => "Snow landwalk".to_string(),
            Self::ChosenType { snow: false } => "Landwalk of the chosen type".to_string(),
            Self::ChosenType { snow: true } => "Snow landwalk of the chosen type".to_string(),
            Self::SacrificedLandTypes => {
                "Landwalk of each of the land types of the sacrificed land".to_string()
            }
        }
    }
}

/// Landwalk and landwalk-like unblockable keyword variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Landwalk {
    pub kind: LandwalkKind,
}

impl Landwalk {
    pub const fn new(kind: LandwalkKind) -> Self {
        Self { kind }
    }
}

impl StaticAbilityKind for Landwalk {
    fn canonical_model(&self) -> Option<super::CompiledStaticAbility> {
        Some(super::CompiledStaticAbility::new(self.kind))
    }

    fn rewrite_text_words(&self, change: ironsmith_core::TextChange)
        -> Result<Option<super::StaticAbility>, crate::continuous::text_changes::TextChangeDomainError>
    {
        let kind = crate::continuous::text_changes::rewrite_landwalk_words(self.kind, change);
        Ok((kind != self.kind).then(|| super::StaticAbility::new(Self { kind })))
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::Landwalk
    }

    fn display(&self) -> String {
        self.kind.display()
    }

    fn is_keyword(&self) -> bool {
        true
    }

    fn grants_evasion(&self) -> bool {
        true
    }

    fn landwalk_kind(&self) -> Option<LandwalkKind> {
        Some(self.kind)
    }

    /// "Target creature gains landwalk of the chosen type until end of turn":
    /// the type is the one chosen earlier in this resolution, stored on the
    /// resolving source (CR 702.14a, 611.2c).
    fn materialize_resolution_values(
        &self,
        game: &crate::game_state::GameState,
        ctx: &mut crate::effects::ExecutionContext<'_>,
    ) -> Result<Option<super::StaticAbility>, crate::effects::ExecutionError> {
        let LandwalkKind::ChosenType { snow } = self.kind else {
            return Ok(None);
        };
        Ok(game.chosen_land_type(ctx.source).map(|subtype| {
            super::StaticAbility::new(Self::new(LandwalkKind::Subtype { subtype, snow }))
        }))
    }
}

/// "Can't be blocked as long as defending player controls an object of the given card type."
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CantBeBlockedAsLongAsDefendingPlayerControlsCardType {
    pub card_type: crate::types::CardType,
}

fn unblockable_card_type_word(card_type: crate::types::CardType) -> &'static str {
    card_type.name()
}

impl CantBeBlockedAsLongAsDefendingPlayerControlsCardType {
    pub const fn new(card_type: crate::types::CardType) -> Self {
        Self { card_type }
    }
}

impl StaticAbilityKind for CantBeBlockedAsLongAsDefendingPlayerControlsCardType {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantBeBlockedAsLongAsDefendingPlayerControlsCardType
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        let type_word = unblockable_card_type_word(self.card_type);
        let article = if matches!(type_word.chars().next(), Some('a' | 'e' | 'i' | 'o' | 'u')) {
            "an"
        } else {
            "a"
        };
        Some(super::RecipientRule::uniform(format!(
            "can't be blocked as long as defending player controls {article} {type_word}"
        )))
    }

    fn grants_evasion(&self) -> bool {
        true
    }

    fn required_defending_player_card_type_for_unblockable(
        &self,
    ) -> Option<crate::types::CardType> {
        Some(self.card_type)
    }
}

/// "Can't be blocked as long as defending player controls a permanent with all listed card types."
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CantBeBlockedAsLongAsDefendingPlayerControlsCardTypes {
    pub card_types: Vec<crate::types::CardType>,
}

impl CantBeBlockedAsLongAsDefendingPlayerControlsCardTypes {
    pub fn new(card_types: Vec<crate::types::CardType>) -> Self {
        assert!(
            !card_types.is_empty(),
            "multi-card-type unblockable condition requires at least one card type"
        );
        Self { card_types }
    }
}

impl StaticAbilityKind for CantBeBlockedAsLongAsDefendingPlayerControlsCardTypes {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantBeBlockedAsLongAsDefendingPlayerControlsCardTypes
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        let type_words = self
            .card_types
            .iter()
            .map(|card_type| unblockable_card_type_word(*card_type))
            .collect::<Vec<_>>()
            .join(" ");
        let article = if matches!(type_words.chars().next(), Some('a' | 'e' | 'i' | 'o' | 'u')) {
            "an"
        } else {
            "a"
        };
        Some(super::RecipientRule::uniform(format!(
            "can't be blocked as long as defending player controls {article} {type_words}"
        )))
    }

    fn grants_evasion(&self) -> bool {
        true
    }

    fn required_defending_player_card_types_for_unblockable(
        &self,
    ) -> Option<Vec<crate::types::CardType>> {
        Some(self.card_types.clone())
    }
}

/// "Can't be blocked as long as defending player controls the most creatures
/// or is tied for the most."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CantBeBlockedWhileDefendingPlayerControlsMostCreatures;

impl StaticAbilityKind for CantBeBlockedWhileDefendingPlayerControlsMostCreatures {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantBeBlockedWhileDefendingPlayerControlsMostCreatures
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        Some(super::RecipientRule::uniform(
            "can't be blocked as long as defending player controls the most creatures or is tied for the most",
        ))
    }

    fn grants_evasion(&self) -> bool {
        true
    }
}

/// "Can't be blocked unless it's attacking its owner or a permanent its owner
/// controls." Checked against the attack target when blockers are declared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CantBeBlockedUnlessAttackingOwnerOrOwnersPermanent;

impl StaticAbilityKind for CantBeBlockedUnlessAttackingOwnerOrOwnersPermanent {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantBeBlockedUnlessAttackingOwnerOrOwnersPermanent
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        Some(super::RecipientRule::numbered(
            "can't be blocked unless it's attacking its owner or a permanent its owner controls",
            "can't be blocked unless they're attacking their owner or a permanent their owner controls",
        ))
    }

    fn grants_evasion(&self) -> bool {
        true
    }
}

/// Can't be blocked by creatures with power N or less.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CantBeBlockedByPowerOrLess {
    pub threshold: i32,
}

impl CantBeBlockedByPowerOrLess {
    pub const fn new(threshold: i32) -> Self {
        Self { threshold }
    }
}

impl StaticAbilityKind for CantBeBlockedByPowerOrLess {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantBeBlockedByPowerOrLess
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        Some(super::RecipientRule::uniform(format!(
            "can't be blocked by creatures with power {} or less",
            self.threshold
        )))
    }

    fn grants_evasion(&self) -> bool {
        true
    }

    fn cant_be_blocked_by_power_or_less(&self) -> Option<i32> {
        Some(self.threshold)
    }
}

/// Can't be blocked by creatures with power N or greater.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CantBeBlockedByPowerOrGreater {
    pub threshold: i32,
}

impl CantBeBlockedByPowerOrGreater {
    pub const fn new(threshold: i32) -> Self {
        Self { threshold }
    }
}

impl StaticAbilityKind for CantBeBlockedByPowerOrGreater {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantBeBlockedByPowerOrGreater
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        Some(super::RecipientRule::uniform(format!(
            "can't be blocked by creatures with power {} or greater",
            self.threshold
        )))
    }

    fn grants_evasion(&self) -> bool {
        true
    }

    fn cant_be_blocked_by_power_or_greater(&self) -> Option<i32> {
        Some(self.threshold)
    }
}

/// Creatures with power less than this creature's power can't block it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CantBeBlockedByLowerPowerThanSource;

impl StaticAbilityKind for CantBeBlockedByLowerPowerThanSource {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantBeBlockedByLowerPowerThanSource
    }

    fn display(&self) -> String {
        "Creatures with power less than this creature's power can't block it".to_string()
    }

    fn grants_evasion(&self) -> bool {
        true
    }
}

/// Can't be blocked by more than N creatures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CantBeBlockedByMoreThan {
    pub max_blockers: usize,
}

impl CantBeBlockedByMoreThan {
    pub const fn new(max_blockers: usize) -> Self {
        Self { max_blockers }
    }
}

impl StaticAbilityKind for CantBeBlockedByMoreThan {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantBeBlockedByMoreThan
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        let noun = if self.max_blockers == 1 {
            "creature"
        } else {
            "creatures"
        };
        // Oracle spells a single blocker as a word: "more than one creature".
        if self.max_blockers == 1 && ironsmith_core::semantic_audit::semantic_audit_active() {
            return Some(super::RecipientRule::uniform("can't be blocked by more than one creature"));
        }
        Some(super::RecipientRule::uniform(format!(
            "can't be blocked by more than {} {}",
            self.max_blockers, noun
        )))
    }

    fn grants_evasion(&self) -> bool {
        true
    }

    fn maximum_blockers(&self) -> Option<usize> {
        Some(self.max_blockers)
    }
}

/// Can't be blocked except by N or more creatures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CantBeBlockedExceptByNOrMore {
    pub min_blockers: usize,
}

impl CantBeBlockedExceptByNOrMore {
    pub const fn new(min_blockers: usize) -> Self {
        Self { min_blockers }
    }
}

impl StaticAbilityKind for CantBeBlockedExceptByNOrMore {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantBeBlockedExceptByNOrMore
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        // The audit reading counts the blockers in words, as printed
        // ("except by three or more creatures").
        if ironsmith_core::semantic_audit::semantic_audit_active()
            && let Some(word) = ironsmith_core::cardinal_word(self.min_blockers as u32)
        {
            return Some(super::RecipientRule::uniform(format!(
                "can't be blocked except by {word} or more creatures"
            )));
        }
        Some(super::RecipientRule::uniform(format!(
            "can't be blocked except by {} or more creatures",
            self.min_blockers
        )))
    }

    fn grants_evasion(&self) -> bool {
        true
    }

    fn minimum_blockers(&self) -> Option<usize> {
        Some(self.min_blockers)
    }
}

// This permission changes capacity, not individual blocking restrictions.
define_combat_ability!(
    CanBlockAnyNumber,
    CanBlockAnyNumber,
    "Can block any number of creatures",
    Some(super::RecipientRule::uniform("can block any number of creatures"))
);

// Can attack as though it didn't have defender.
define_combat_ability!(
    CanAttackAsThoughNoDefender,
    CanAttackAsThoughNoDefender,
    "Can attack as though it didn't have defender",
    Some(super::RecipientRule::numbered(
        "can attack as though it didn't have defender",
        "can attack as though they didn't have defender",
    ))
);

/// A defender exception scoped to defending players who attacked this
/// creature's controller during their most recent turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CanAttackPlayersWhoAttackedControllerLastTurnAsThoughNoDefender;

impl StaticAbilityKind for CanAttackPlayersWhoAttackedControllerLastTurnAsThoughNoDefender {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CanAttackAsThoughNoDefender
    }

    fn display(&self) -> String {
        "This creature can attack players who attacked you during their last turn as though it didn't have defender".to_string()
    }

    fn can_attack_specific_defender(
        &self,
        game: &GameState,
        _source: ObjectId,
        controller: PlayerId,
        defending_player: PlayerId,
    ) -> Option<bool> {
        let attacked_controller = game
            .last_turn_history_for_player(defending_player)
            .is_some_and(|history| {
                history.projected_records().any(|record| {
                    record
                        .event
                        .downcast::<crate::events::combat::CreatureAttackedEvent>()
                        .is_some_and(|event| {
                            matches!(
                                event.target,
                                crate::triggers::event::AttackEventTarget::Player(player)
                                    if player == controller
                            )
                        })
                })
            });
        Some(attacked_controller)
    }
}

// Can attack as though it had haste. This is attack-only, not the haste keyword.
define_combat_ability!(
    CanAttackAsThoughHaste,
    CanAttackAsThoughHaste,
    "Can attack as though it had haste",
    Some(super::RecipientRule::numbered(
        "can attack as though it had haste",
        "can attack as though they had haste",
    ))
);

// "All creatures can attack your opponents and planeswalkers your opponents
// control as though those creatures had haste." (Frenzied Saddlebrute): a
// source-level permission read by attack legality per defending player.
define_combat_ability!(
    CreaturesCanAttackOpponentsAsThoughHaste,
    CreaturesCanAttackOpponentsAsThoughHaste,
    "All creatures can attack your opponents and planeswalkers your opponents control as though those creatures had haste"
);

/// Must attack each combat if able.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MustAttack;

impl StaticAbilityKind for MustAttack {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::MustAttack
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        Some(super::RecipientRule::numbered("attacks each combat if able", "attack each combat if able"))
    }

    // Note: Must attack checking is done in the combat rules engine
    // by checking if creatures have this ability, rather than using a tracker.
}

/// Goaded by the controller of another permanent, usually an Aura.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GoadedBySourceController {
    source: ObjectId,
}

impl GoadedBySourceController {
    pub const fn new(source: ObjectId) -> Self {
        Self { source }
    }
}

impl StaticAbilityKind for GoadedBySourceController {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::GoadedBySourceController
    }

    fn display(&self) -> String {
        "Goaded".to_string()
    }

    fn goaded_by_player(
        &self,
        game: &GameState,
        source: ObjectId,
        _controller: PlayerId,
    ) -> Option<PlayerId> {
        let timestamp = game
            .effect_store
            .continuous_effects
            .get_object_timestamp(self.source)?;
        if game
            .effect_store
            .goad_cleared_at
            .get(&source)
            .is_some_and(|cleared| *cleared >= timestamp)
        {
            return None;
        }
        game.object(self.source)
            .map(|object| game.controller_of(object))
    }
}

/// The object enchanted/equipped by this permanent is goaded by this permanent's controller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachedGoadedBySourceController {
    display: String,
}

impl AttachedGoadedBySourceController {
    pub fn new(display: impl Into<String>) -> Self {
        Self {
            display: display.into(),
        }
    }
}

impl StaticAbilityKind for AttachedGoadedBySourceController {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::AttachedGoadedBySourceController
    }

    fn display(&self) -> String {
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            // Goad by an attached permanent is always by its controller
            // (CR 701.15a), the printed "Enchanted creature is goaded".
            return "The permanent this is attached to is goaded".to_string();
        }
        self.display.clone()
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<crate::continuous::ContinuousEffect> {
        vec![
            crate::continuous::ContinuousEffect::new(
                source,
                controller,
                crate::continuous::EffectTarget::AttachedTo(source),
                crate::continuous::Modification::AddAbility(
                    crate::static_abilities::StaticAbility::goaded_by_source_controller(source),
                ),
            )
            .with_source_type(crate::continuous::EffectSourceType::StaticAbility),
        ]
    }
}

/// Must attack the controller of the object enchanted/equipped by another source if able.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MustAttackAttachedController {
    attachment_source: ObjectId,
}

impl MustAttackAttachedController {
    pub const fn new(attachment_source: ObjectId) -> Self {
        Self { attachment_source }
    }
}

impl StaticAbilityKind for MustAttackAttachedController {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::MustAttackAttachedController
    }

    fn display(&self) -> String {
        "Attacks enchanted creature's controller each combat if able".to_string()
    }

    fn required_attack_player(
        &self,
        game: &GameState,
        _source: ObjectId,
        _controller: PlayerId,
    ) -> Option<PlayerId> {
        let target = game.object(self.attachment_source)?.attached_to?;
        match target {
            crate::object::AttachmentTarget::Object(object_id) => game.controller_of_id(object_id),
            crate::object::AttachmentTarget::Player(player) => Some(player),
        }
    }
}

/// All creatures attack the enchanted creature's controller each combat if able.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AllCreaturesAttackAttachedControllerEachCombatIfAble;

impl StaticAbilityKind for AllCreaturesAttackAttachedControllerEachCombatIfAble {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::AllCreaturesAttackAttachedControllerEachCombatIfAble
    }

    fn display(&self) -> String {
        "All creatures attack enchanted creature's controller each combat if able".to_string()
    }

    fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        _game: &GameState,
    ) -> Vec<crate::continuous::ContinuousEffect> {
        vec![
            crate::continuous::ContinuousEffect::new(
                source,
                controller,
                crate::continuous::EffectTarget::AllCreatures,
                crate::continuous::Modification::AddAbility(
                    crate::static_abilities::StaticAbility::must_attack_attached_controller(source),
                ),
            )
            .with_source_type(crate::continuous::EffectSourceType::StaticAbility),
        ]
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum CantAttackUnlessConditionSpec {
    /// Controller controls more permanents matching this filter than defending player.
    ControllerControlsMoreThanDefendingPlayer(ObjectFilter),
    /// Source/controller-scoped requirement that does not depend on the chosen defender.
    SourceCondition(crate::ConditionExpr),
    /// Battlefield-global count requirement (independent of controller/defender).
    BattlefieldCountAtLeast {
        filter: ObjectFilter,
        count: u32,
    },
    /// Controller's graveyard size requirement.
    ControllerGraveyardHasCardsAtLeast(u32),
    /// Defending-player-scoped requirement.
    DefendingPlayerCondition(DefendingPlayerAttackCondition),
    OpponentWasDealtDamageThisTurn,
    /// Requirement that depends on the full attacking group being declared.
    AttackingGroupCondition(AttackingGroupAttackCondition),
    /// Requirement paid when attackers are declared.
    AttackCost(AttackCostCondition),
}

#[derive(Debug, Clone, PartialEq)]
pub enum DefendingPlayerAttackCondition {
    IsPoisoned,
    HasCardsInGraveyardOrMore(u32),
    Controls(ObjectFilter),
    ControlsEnchantmentOrEnchantedPermanent,
    IsMonarch,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AttackingGroupAttackCondition {
    AtLeastNOtherCreaturesAttack(u32),
    CreatureWithGreaterPowerAlsoAttacks,
    BlackOrGreenCreatureAlsoAttacks,
    AtLeastNOtherCreaturesBlock(u32),
    CreatureWithGreaterPowerAlsoBlocks,
    CreatureOfColorsAlsoAttacks(crate::color::ColorSet),
}

impl AttackingGroupAttackCondition {
    /// Whether this group condition constrains the blocker declaration rather
    /// than the attacker declaration.
    pub fn is_blocking_group(&self) -> bool {
        matches!(
            self,
            Self::AtLeastNOtherCreaturesBlock(_) | Self::CreatureWithGreaterPowerAlsoBlocks
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum AttackCostCondition {
    SacrificePermanents {
        filter: ObjectFilter,
        count: u32,
    },
    ReturnPermanentsToOwnersHand {
        filter: ObjectFilter,
        count: u32,
    },
    PayGenericPerSourceCounter {
        counter_type: CounterType,
        amount_per_counter: u32,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct CantAttackUnlessCondition {
    pub condition: CantAttackUnlessConditionSpec,
    pub display_text: String,
}

impl CantAttackUnlessCondition {
    fn strip_indefinite_article(text: &str) -> &str {
        text.strip_prefix("an ")
            .or_else(|| text.strip_prefix("a "))
            .unwrap_or(text)
    }

    fn pluralize_noun_phrase(noun: &str) -> String {
        if noun.ends_with('s') {
            noun.to_string()
        } else {
            format!("{noun}s")
        }
    }

    fn describe_source_condition(condition: &crate::ConditionExpr) -> String {
        match condition {
            crate::ConditionExpr::YouControl(filter) => {
                format!("you control {}", filter.description())
            }
            crate::ConditionExpr::PlayerHasAtLeast {
                player: crate::target::PlayerFilter::You,
                filter,
                count,
            } => {
                let described = filter.description();
                let noun = Self::strip_indefinite_article(&described);
                if *count <= 1 {
                    format!("you control {described}")
                } else {
                    format!(
                        "you control {count} or more {}",
                        Self::pluralize_noun_phrase(noun)
                    )
                }
            }
            crate::ConditionExpr::SourceAttackedThisTurn => {
                "this creature attacked this turn".to_string()
            }
            crate::ConditionExpr::SourceAttackedBattleThisTurn => {
                "this creature attacked a battle this turn".to_string()
            }
            crate::ConditionExpr::SourceCameUnderYourControlThisTurn => {
                "this creature came under your control this turn".to_string()
            }
            crate::ConditionExpr::Not(inner)
                if matches!(&**inner, crate::ConditionExpr::SourceAttackedThisTurn) =>
            {
                "this creature didn't attack this turn".to_string()
            }
            crate::ConditionExpr::Or(left, right) => format!(
                "{} or {}",
                Self::describe_source_condition(left),
                Self::describe_source_condition(right)
            ),
            crate::ConditionExpr::And(left, right) => format!(
                "{} and {}",
                Self::describe_source_condition(left),
                Self::describe_source_condition(right)
            ),
            _ => "the stated condition is met".to_string(),
        }
    }

    fn canonical_display_for_condition(condition: &CantAttackUnlessConditionSpec) -> String {
        match condition {
            CantAttackUnlessConditionSpec::ControllerControlsMoreThanDefendingPlayer(filter) => {
                let described = filter.description();
                let noun = Self::strip_indefinite_article(&described);
                format!(
                    "Can't attack unless you control more {} than defending player",
                    Self::pluralize_noun_phrase(noun)
                )
            }
            CantAttackUnlessConditionSpec::SourceCondition(source_condition) => format!(
                "Can't attack unless {}",
                Self::describe_source_condition(source_condition)
            ),
            CantAttackUnlessConditionSpec::BattlefieldCountAtLeast { filter, count } => {
                let described = filter.description();
                if *count <= 1 {
                    format!("Can't attack unless there is {described} on the battlefield")
                } else {
                    let noun = Self::strip_indefinite_article(&described);
                    format!(
                        "Can't attack unless there are {count} or more {} on the battlefield",
                        Self::pluralize_noun_phrase(noun)
                    )
                }
            }
            CantAttackUnlessConditionSpec::ControllerGraveyardHasCardsAtLeast(count) => {
                format!("Can't attack unless there are {count} or more cards in your graveyard")
            }
            CantAttackUnlessConditionSpec::DefendingPlayerCondition(defender_condition) => {
                let clause = match defender_condition {
                    DefendingPlayerAttackCondition::IsPoisoned => {
                        "defending player is poisoned".to_string()
                    }
                    DefendingPlayerAttackCondition::HasCardsInGraveyardOrMore(count) => {
                        format!("defending player has {count} or more cards in their graveyard")
                    }
                    DefendingPlayerAttackCondition::Controls(filter) => {
                        format!("defending player controls {}", filter.description())
                    }
                    DefendingPlayerAttackCondition::ControlsEnchantmentOrEnchantedPermanent => {
                        "defending player controls an enchantment or an enchanted permanent"
                            .to_string()
                    }
                    DefendingPlayerAttackCondition::IsMonarch => {
                        "defending player is the monarch".to_string()
                    }
                };
                format!("Can't attack unless {clause}")
            }
            CantAttackUnlessConditionSpec::OpponentWasDealtDamageThisTurn => {
                "Can't attack unless an opponent has been dealt damage this turn".to_string()
            }
            CantAttackUnlessConditionSpec::AttackingGroupCondition(group_condition) => {
                let clause = match group_condition {
                    AttackingGroupAttackCondition::AtLeastNOtherCreaturesAttack(count) => {
                        format!("at least {count} other creatures attack")
                    }
                    AttackingGroupAttackCondition::CreatureWithGreaterPowerAlsoAttacks => {
                        "a creature with greater power also attacks".to_string()
                    }
                    AttackingGroupAttackCondition::CreatureOfColorsAlsoAttacks(colors) => {
                        format!("a {} creature also attacks", crate::color::Color::ALL.into_iter().filter(|c| colors.contains(*c)).map(|c| c.name()).collect::<Vec<_>>().join(" or "))
                    }
                    AttackingGroupAttackCondition::BlackOrGreenCreatureAlsoAttacks => {
                        "a black or green creature also attacks".to_string()
                    }
                    AttackingGroupAttackCondition::AtLeastNOtherCreaturesBlock(count) => {
                        format!("at least {count} other creatures block")
                    }
                    AttackingGroupAttackCondition::CreatureWithGreaterPowerAlsoBlocks => {
                        "a creature with greater power also blocks".to_string()
                    }
                };
                if group_condition.is_blocking_group() {
                    format!("Can't block unless {clause}")
                } else {
                    format!("Can't attack unless {clause}")
                }
            }
            CantAttackUnlessConditionSpec::AttackCost(cost_condition) => {
                let clause = match cost_condition {
                    AttackCostCondition::SacrificePermanents { filter, count } => {
                        let described = filter.description();
                        if *count <= 1 {
                            format!("you sacrifice {described}")
                        } else {
                            let noun = Self::strip_indefinite_article(&described);
                            format!(
                                "you sacrifice {count} {}",
                                Self::pluralize_noun_phrase(noun)
                            )
                        }
                    }
                    AttackCostCondition::ReturnPermanentsToOwnersHand { filter, count } => {
                        let described = filter.description();
                        if *count <= 1 {
                            format!("you return {described} to its owner's hand")
                        } else {
                            let noun = Self::strip_indefinite_article(&described);
                            format!(
                                "you return {count} {} to their owners' hands",
                                Self::pluralize_noun_phrase(noun)
                            )
                        }
                    }
                    AttackCostCondition::PayGenericPerSourceCounter {
                        counter_type,
                        amount_per_counter,
                    } => {
                        if *amount_per_counter == 1 {
                            format!(
                                "you pay {{1}} for each {} counter on it",
                                counter_type.description()
                            )
                        } else {
                            format!(
                                "you pay {{{amount_per_counter}}} for each {} counter on it",
                                counter_type.description()
                            )
                        }
                    }
                };
                format!("Can't attack unless {clause}")
            }
        }
    }

    pub fn new(condition: CantAttackUnlessConditionSpec, display_text: impl Into<String>) -> Self {
        let display_text = display_text.into();
        Self {
            display_text: if display_text.trim().is_empty() {
                Self::canonical_display_for_condition(&condition)
            } else {
                display_text
            },
            condition,
        }
    }

    fn source_condition_without_defender(&self) -> Option<crate::ConditionExpr> {
        match &self.condition {
            CantAttackUnlessConditionSpec::SourceCondition(condition) => Some(condition.clone()),
            _ => None,
        }
    }

    fn evaluate_source_condition_without_defender(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<bool> {
        let condition = self.source_condition_without_defender()?;
        let eval_ctx = crate::condition_eval::ExternalEvaluationContext {
            controller,
            source,
            defending_player: None,
            attacking_player: Some(controller),
            filter_source: Some(source),
            iterated_player: None,
            triggering_event: None,
            trigger_identity: None,
            ability_index: None,
            options: Default::default(),
        };
        Some(crate::condition_eval::evaluate_condition_external(
            game, &condition, &eval_ctx,
        ))
    }

    fn battlefield_count_matching(
        game: &GameState,
        filter: &ObjectFilter,
        controller: Option<PlayerId>,
        observer: PlayerId,
    ) -> usize {
        let mut battlefield_filter = filter.clone();
        battlefield_filter.zone = Some(Zone::Battlefield);
        let filter_ctx = crate::target::FilterContext::default();

        game.battlefield
            .iter()
            .filter_map(|&id| game.object(id))
            .filter(|obj| {
                game.object_is_within_range(observer, obj.id, None)
                    && controller.is_none_or(|player| game.controller_of(obj) == player)
                    && battlefield_filter.matches(obj, &filter_ctx, game)
            })
            .count()
    }

    fn player_controls_more_matching(
        game: &GameState,
        player: PlayerId,
        other: PlayerId,
        filter: &ObjectFilter,
    ) -> bool {
        Self::battlefield_count_matching(game, filter, Some(player), player)
            > Self::battlefield_count_matching(game, filter, Some(other), player)
    }

    fn source_can_attack_without_defender(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<bool> {
        if let Some(result) =
            self.evaluate_source_condition_without_defender(game, source, controller)
        {
            return Some(result);
        }

        match &self.condition {
            CantAttackUnlessConditionSpec::BattlefieldCountAtLeast { filter, count } => {
                Some(Self::battlefield_count_matching(game, filter, None, controller) >= *count as usize)
            }
            CantAttackUnlessConditionSpec::ControllerGraveyardHasCardsAtLeast(count) => Some(
                game.player(controller)
                    .is_some_and(|player| player.graveyard.len() >= *count as usize),
            ),
            CantAttackUnlessConditionSpec::OpponentWasDealtDamageThisTurn => {
                Some(game.opponents_in_source_range(controller, Some(source)).any(|player| {
                    game
                            .turn_store
                            .turn_history
                            .player_was_dealt_damage_this_turn(player.id)
                }))
            }
            CantAttackUnlessConditionSpec::ControllerControlsMoreThanDefendingPlayer(_)
            | CantAttackUnlessConditionSpec::SourceCondition(_)
            | CantAttackUnlessConditionSpec::DefendingPlayerCondition(_)
            | CantAttackUnlessConditionSpec::AttackingGroupCondition(_)
            | CantAttackUnlessConditionSpec::AttackCost(_) => None,
        }
    }

    fn source_can_attack_defender(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        defending_player: PlayerId,
    ) -> Option<bool> {
        use crate::types::{CardType, Subtype};

        match &self.condition {
            CantAttackUnlessConditionSpec::ControllerControlsMoreThanDefendingPlayer(filter) => {
                Some(Self::player_controls_more_matching(
                    game,
                    controller,
                    defending_player,
                    filter,
                ))
            }
            CantAttackUnlessConditionSpec::DefendingPlayerCondition(condition) => match condition {
                DefendingPlayerAttackCondition::IsPoisoned => Some(
                    game.player(defending_player)
                        .is_some_and(|player| player.poison_counters > 0),
                ),
                DefendingPlayerAttackCondition::HasCardsInGraveyardOrMore(count) => Some(
                    game.player(defending_player)
                        .is_some_and(|player| player.graveyard.len() >= *count as usize),
                ),
                DefendingPlayerAttackCondition::ControlsEnchantmentOrEnchantedPermanent => {
                    Some(game.battlefield.iter().any(|&id| {
                        game.object(id).is_some_and(|obj| {
                            game.controller_of(obj) == defending_player
                                && (game.object_has_card_type(obj.id, CardType::Enchantment)
                                    || obj.attachments.iter().any(|attachment_id| {
                                        game.object(*attachment_id).is_some_and(|attachment| {
                                            game.calculated_subtypes(attachment.id)
                                                .contains(&Subtype::Aura)
                                        })
                                    }))
                        })
                    }))
                }
                DefendingPlayerAttackCondition::Controls(filter) => {
                    Some(crate::condition_eval::evaluate_condition_external(
                        game,
                        &crate::ConditionExpr::PlayerHasAtLeast {
                            player: crate::target::PlayerFilter::Defending,
                            filter: filter.clone(),
                            count: 1,
                        },
                        &crate::condition_eval::ExternalEvaluationContext {
                            controller,
                            source,
                            defending_player: Some(defending_player),
                            attacking_player: Some(controller),
                            filter_source: Some(source),
                            iterated_player: None,
                            triggering_event: None,
                            trigger_identity: None,
                            ability_index: None,
                            options: Default::default(),
                        },
                    ))
                }
                DefendingPlayerAttackCondition::IsMonarch => {
                    Some(game.monarch() == Some(defending_player))
                }
            },
            CantAttackUnlessConditionSpec::SourceCondition(_)
            | CantAttackUnlessConditionSpec::BattlefieldCountAtLeast { .. }
            | CantAttackUnlessConditionSpec::ControllerGraveyardHasCardsAtLeast(_)
            | CantAttackUnlessConditionSpec::OpponentWasDealtDamageThisTurn
            | CantAttackUnlessConditionSpec::AttackingGroupCondition(_)
            | CantAttackUnlessConditionSpec::AttackCost(_) => None,
        }
    }

    fn source_can_attack_with_group(
        &self,
        game: &GameState,
        source: ObjectId,
        attacking_creatures: &[ObjectId],
    ) -> Option<bool> {
        use crate::types::CardType;

        match &self.condition {
            CantAttackUnlessConditionSpec::AttackingGroupCondition(condition) => match condition {
                AttackingGroupAttackCondition::AtLeastNOtherCreaturesAttack(required) => {
                    let other_attacking_creatures = attacking_creatures
                        .iter()
                        .copied()
                        .filter(|id| *id != source)
                        .filter(|id| game.object_has_card_type(*id, CardType::Creature))
                        .count() as u32;
                    Some(other_attacking_creatures >= *required)
                }
                AttackingGroupAttackCondition::CreatureWithGreaterPowerAlsoAttacks => {
                    let source_power = game
                        .calculated_power(source)
                        .or_else(|| game.object(source).and_then(|obj| obj.power()))
                        .unwrap_or(0);
                    Some(attacking_creatures.iter().any(|id| {
                        if *id == source {
                            return false;
                        }
                        game.object(*id).is_some_and(|obj| {
                            game.object_has_card_type(obj.id, CardType::Creature)
                                && game
                                    .calculated_power(obj.id)
                                    .or_else(|| obj.power())
                                    .is_some_and(|power| power > source_power)
                        })
                    }))
                }
                colors_condition @ (AttackingGroupAttackCondition::BlackOrGreenCreatureAlsoAttacks | AttackingGroupAttackCondition::CreatureOfColorsAlsoAttacks(_)) => {
                    let required = match colors_condition {
                        AttackingGroupAttackCondition::CreatureOfColorsAlsoAttacks(colors) => *colors,
                        _ => crate::color::ColorSet::BLACK.union(crate::color::ColorSet::GREEN),
                    };
                    Some(attacking_creatures.iter().any(|id| {
                        if *id == source {
                            return false;
                        }
                        game.object(*id).is_some_and(|obj| {
                            game.object_has_card_type(obj.id, CardType::Creature) && {
                                let colors = game
                                    .calculated_characteristics(obj.id)
                                    .map(|chars| chars.colors)
                                    .unwrap_or(obj.colors());
                                !colors.intersection(required).is_empty()
                            }
                        })
                    }))
                }
                AttackingGroupAttackCondition::AtLeastNOtherCreaturesBlock(_)
                | AttackingGroupAttackCondition::CreatureWithGreaterPowerAlsoBlocks => None,
            },
            CantAttackUnlessConditionSpec::ControllerControlsMoreThanDefendingPlayer(_)
            | CantAttackUnlessConditionSpec::SourceCondition(_)
            | CantAttackUnlessConditionSpec::BattlefieldCountAtLeast { .. }
            | CantAttackUnlessConditionSpec::ControllerGraveyardHasCardsAtLeast(_)
            | CantAttackUnlessConditionSpec::DefendingPlayerCondition(_)
            | CantAttackUnlessConditionSpec::OpponentWasDealtDamageThisTurn
            | CantAttackUnlessConditionSpec::AttackCost(_) => None,
        }
    }

    /// Describe the payment as ordinary composable cost instructions. The
    /// declaration owner supplies ordering, replay and its actual chooser.
    fn non_mana_attack_cost_program(
        condition: &AttackCostCondition,
    ) -> Option<crate::cost::TotalCost> {
        match condition {
            AttackCostCondition::SacrificePermanents { filter, count } => Some(if *count == 0 {
                crate::cost::TotalCost::free()
            } else {
                crate::cost::TotalCost::from_cost(crate::costs::Cost::effect(
                    crate::effects::SacrificeEffect::you(
                        filter.clone().in_zone(Zone::Battlefield),
                        *count,
                    ),
                ))
            }),
            AttackCostCondition::ReturnPermanentsToOwnersHand { filter, count } => {
                if *count == 0 {
                    return Some(crate::cost::TotalCost::free());
                }
                let mut candidates = ObjectFilter::default()
                    .in_zone(Zone::Battlefield)
                    .you_control();
                candidates
                    .any_of
                    .push(filter.clone().in_zone(Zone::Battlefield));
                let tag = crate::tag::TagKey::from("attack_cost_returned");
                // Selection and its consumer are one payment unit; other
                // combat costs may be reordered around this unit, not inside it.
                Some(crate::cost::TotalCost::from_cost(
                    crate::costs::Cost::effect(crate::effects::SequenceEffect::new(vec![
                        crate::effect::Effect::choose_objects(
                            candidates,
                            crate::effect::ChoiceCount::exactly(*count as usize),
                            crate::target::PlayerFilter::You,
                            tag.clone(),
                        ),
                        crate::effect::Effect::new(crate::effects::ReturnToHandEffect::with_spec(
                            crate::target::ChooseSpec::Tagged(tag),
                        )),
                    ])),
                ))
            }
            AttackCostCondition::PayGenericPerSourceCounter { .. } => None,
        }
    }

    fn can_pay_attack_cost_now(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<bool> {
        match &self.condition {
            CantAttackUnlessConditionSpec::AttackCost(cost) => match cost {
                AttackCostCondition::SacrificePermanents { .. }
                | AttackCostCondition::ReturnPermanentsToOwnersHand { .. } => {
                    let program = Self::non_mana_attack_cost_program(cost)?;
                    Some(
                        crate::cost::can_pay_cost_with_reason(
                            game,
                            source,
                            controller,
                            &program,
                            crate::costs::PaymentReason::Other,
                        )
                        .is_ok(),
                    )
                }
                AttackCostCondition::PayGenericPerSourceCounter { .. } => {
                    Some(game.object(source).is_some())
                }
            },
            CantAttackUnlessConditionSpec::ControllerControlsMoreThanDefendingPlayer(_)
            | CantAttackUnlessConditionSpec::SourceCondition(_)
            | CantAttackUnlessConditionSpec::BattlefieldCountAtLeast { .. }
            | CantAttackUnlessConditionSpec::ControllerGraveyardHasCardsAtLeast(_)
            | CantAttackUnlessConditionSpec::DefendingPlayerCondition(_)
            | CantAttackUnlessConditionSpec::OpponentWasDealtDamageThisTurn
            | CantAttackUnlessConditionSpec::AttackingGroupCondition(_) => None,
        }
    }

    fn attack_generic_mana_requirement(
        &self,
        game: &GameState,
        source: ObjectId,
        _controller: PlayerId,
    ) -> Option<u32> {
        match &self.condition {
            CantAttackUnlessConditionSpec::AttackCost(
                AttackCostCondition::PayGenericPerSourceCounter {
                    counter_type,
                    amount_per_counter,
                },
            ) => {
                let amount = game
                    .object(source)
                    .and_then(|obj| obj.counters.get(counter_type).copied())
                    .unwrap_or(0);
                Some(amount.saturating_mul(*amount_per_counter))
            }
            _ => None,
        }
    }

    #[cfg(test)]
    fn pay_sacrifice_attack_cost(
        game: &mut GameState,
        source: ObjectId,
        controller: PlayerId,
        count: u32,
        filter: &ObjectFilter,
    ) -> Result<(), String> {
        let program =
            Self::non_mana_attack_cost_program(&AttackCostCondition::SacrificePermanents {
                filter: filter.clone(),
                count,
            })
            .expect("sacrifice cost has a composed program");
        crate::special_actions::pay_total_cost_with_choice(
            game,
            controller,
            source,
            &program,
            crate::costs::PaymentReason::Other,
            &mut crate::decision::SelectFirstDecisionMaker,
        )
        .map_err(|error| error.to_string())
    }

    #[cfg(test)]
    fn pay_return_permanents_attack_cost(
        game: &mut GameState,
        source: ObjectId,
        controller: PlayerId,
        filter: &ObjectFilter,
        count: u32,
    ) -> Result<(), String> {
        let program = Self::non_mana_attack_cost_program(
            &AttackCostCondition::ReturnPermanentsToOwnersHand {
                filter: filter.clone(),
                count,
            },
        )
        .expect("return cost has a composed program");
        crate::special_actions::pay_total_cost_with_choice(
            game,
            controller,
            source,
            &program,
            crate::costs::PaymentReason::Other,
            &mut crate::decision::SelectFirstDecisionMaker,
        )
        .map_err(|error| error.to_string())
    }

}

impl StaticAbilityKind for CantAttackUnlessCondition {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantAttackUnlessCondition
    }

    fn display(&self) -> String {
        self.display_text.clone()
    }

    fn apply_restrictions(&self, game: &mut GameState, source: ObjectId, controller: PlayerId) {
        let Some(can_attack) = self.source_can_attack_without_defender(game, source, controller)
        else {
            return;
        };
        if can_attack {
            return;
        }

        let mut tracker = CantEffectTracker::default();
        Restriction::attack(ObjectFilter::specific(source)).apply(
            game,
            &mut tracker,
            controller,
            Some(source),
            None,
        );
        game.effect_store.cant_effects.merge(tracker);
    }

    fn can_attack_specific_defender(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        defending_player: PlayerId,
    ) -> Option<bool> {
        self.source_can_attack_defender(game, source, controller, defending_player)
    }

    fn can_attack_with_attacking_group(
        &self,
        game: &GameState,
        source: ObjectId,
        _controller: PlayerId,
        attacking_creatures: &[ObjectId],
    ) -> Option<bool> {
        self.source_can_attack_with_group(game, source, attacking_creatures)
    }

    fn can_block_with_blocking_group(
        &self,
        game: &GameState,
        source: ObjectId,
        blocking_creatures: &[ObjectId],
    ) -> Option<bool> {
        use crate::types::CardType;

        let CantAttackUnlessConditionSpec::AttackingGroupCondition(condition) = &self.condition
        else {
            return None;
        };
        let other_blockers = move || {
            blocking_creatures
                .iter()
                .copied()
                .filter(move |id| *id != source)
                .filter(move |id| game.object_has_card_type(*id, CardType::Creature))
        };
        match condition {
            AttackingGroupAttackCondition::AtLeastNOtherCreaturesBlock(required) => {
                Some((other_blockers().count() as u32) >= *required)
            }
            AttackingGroupAttackCondition::CreatureWithGreaterPowerAlsoBlocks => {
                let source_power = game
                    .calculated_power(source)
                    .or_else(|| game.object(source).and_then(|obj| obj.power()))
                    .unwrap_or(0);
                Some(other_blockers().any(|id| {
                    game.calculated_power(id)
                        .or_else(|| game.object(id).and_then(|obj| obj.power()))
                        .is_some_and(|power| power > source_power)
                }))
            }
            _ => None,
        }
    }

    fn can_pay_attack_cost(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<bool> {
        self.can_pay_attack_cost_now(game, source, controller)
    }

    fn generic_attack_mana_cost_for_source(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<u32> {
        self.attack_generic_mana_requirement(game, source, controller)
    }

    fn self_attack_cost_for_declaration(
        &self,
        _game: &GameState,
        source: ObjectId,
        _controller: PlayerId,
        attacker: ObjectId,
    ) -> Option<crate::cost::TotalCost> {
        if source != attacker {
            return None;
        }
        let CantAttackUnlessConditionSpec::AttackCost(cost) = &self.condition else {
            return None;
        };
        Self::non_mana_attack_cost_program(cost)
    }
}

/// "Creatures can't attack you unless their controller pays {N} for each creature they control
/// that's attacking you."
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CantAttackYouUnlessControllerPaysPerAttacker {
    amount: u32,
}

impl CantAttackYouUnlessControllerPaysPerAttacker {
    pub fn new(amount: u32) -> Self {
        Self { amount }
    }
}

impl StaticAbilityKind for CantAttackYouUnlessControllerPaysPerAttacker {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantAttackYouUnlessControllerPaysPerAttacker
    }

    fn display(&self) -> String {
        format!(
            "Creatures can't attack you unless their controller pays {{{}}} for each creature they control that's attacking you",
            self.amount
        )
    }

    fn generic_attack_tax_per_attacker_against_you(
        &self,
        _game: &GameState,
        _source: ObjectId,
        _controller: PlayerId,
    ) -> Option<u32> {
        Some(self.amount)
    }
}

/// "Creatures can't attack you or planeswalkers you control unless their controller
/// pays {N} for each of those creatures."
///
/// Oracle pairs the planeswalker-inclusive restriction with the shorter "each of
/// those creatures" payment wording, so the two travel together as one surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CantAttackYouOrPlaneswalkersUnlessControllerPaysPerAttacker {
    amount: u32,
}

impl CantAttackYouOrPlaneswalkersUnlessControllerPaysPerAttacker {
    pub fn new(amount: u32) -> Self {
        Self { amount }
    }
}

impl StaticAbilityKind for CantAttackYouOrPlaneswalkersUnlessControllerPaysPerAttacker {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantAttackYouOrPlaneswalkersUnlessControllerPaysPerAttacker
    }

    fn display(&self) -> String {
        format!(
            "Creatures can't attack you or planeswalkers you control unless their controller pays {{{}}} for each of those creatures",
            self.amount
        )
    }

    fn generic_attack_tax_per_attacker_against_you(
        &self,
        _game: &GameState,
        _source: ObjectId,
        _controller: PlayerId,
    ) -> Option<u32> {
        Some(self.amount)
    }

    fn generic_attack_tax_applies_to(&self, target: AttackTaxTargetKind) -> bool {
        matches!(
            target,
            AttackTaxTargetKind::Player | AttackTaxTargetKind::Planeswalker
        )
    }
}

fn count_basic_land_types_among_lands_you_control(game: &GameState, controller: PlayerId) -> u32 {
    use crate::types::{CardType, Subtype};
    use std::collections::HashSet;

    let mut seen = HashSet::new();
    for &object_id in &game.battlefield {
        let Some(object) = game.object(object_id) else {
            continue;
        };
        if game.controller_of(object) != controller
            || !game.object_has_card_type(object_id, CardType::Land)
        {
            continue;
        }

        for subtype in game.calculated_subtypes(object_id) {
            if matches!(
                subtype,
                Subtype::Plains
                    | Subtype::Island
                    | Subtype::Swamp
                    | Subtype::Mountain
                    | Subtype::Forest
            ) {
                seen.insert(subtype);
            }
        }
    }

    seen.len() as u32
}

/// "Creatures can't attack you unless their controller pays {X} for each creature they control
/// that's attacking you, where X is the number of basic land types among lands you control."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CantAttackYouUnlessControllerPaysPerAttackerBasicLandTypesAmongLandsYouControl;

impl StaticAbilityKind
    for CantAttackYouUnlessControllerPaysPerAttackerBasicLandTypesAmongLandsYouControl
{
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantAttackYouUnlessControllerPaysPerAttackerBasicLandTypesAmongLandsYouControl
    }

    fn display(&self) -> String {
        "Creatures can't attack you unless their controller pays {X} for each creature they control that's attacking you, where X is the number of basic land types among lands you control".to_string()
    }

    fn generic_attack_tax_per_attacker_against_you(
        &self,
        game: &GameState,
        _source: ObjectId,
        controller: PlayerId,
    ) -> Option<u32> {
        Some(count_basic_land_types_among_lands_you_control(
            game, controller,
        ))
    }
}

/// Must block if able.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MustBlock;

impl StaticAbilityKind for MustBlock {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::MustBlock
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        Some(super::RecipientRule::numbered("blocks each combat if able", "block each combat if able"))
    }

    // Note: Must block checking is done in the combat rules engine
    // by checking if creatures have this ability, rather than using a tracker.
}

/// Can't attack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CantAttack;

impl StaticAbilityKind for CantAttack {
    fn compiled_model(&self) -> Option<&super::CompiledStaticAbility> {
        static MODEL: std::sync::LazyLock<super::CompiledStaticAbility> =
            std::sync::LazyLock::new(|| super::CompiledStaticAbility {
                id: Some(StaticAbilityId::CantAttack),
                label: "Can't attack".to_owned(),
                payload: ironsmith_core::StaticAbilityPayload::None,
            });
        Some(&MODEL)
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantAttack
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        Some(super::RecipientRule::uniform("can't attack"))
    }

    fn apply_restrictions(&self, game: &mut GameState, source: ObjectId, _controller: PlayerId) {
        let mut tracker = CantEffectTracker::default();
        Restriction::attack(ObjectFilter::specific(source)).apply(
            game,
            &mut tracker,
            _controller,
            Some(source),
            None,
        );
        game.effect_store.cant_effects.merge(tracker);
    }
}

/// Can't attack its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CantAttackItsOwner;

impl StaticAbilityKind for CantAttackItsOwner {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantAttackItsOwner
    }

    fn display(&self) -> String {
        "This creature can't attack its owner.".to_string()
    }

    fn can_attack_specific_defender(
        &self,
        game: &GameState,
        source: ObjectId,
        _controller: PlayerId,
        defending_player: PlayerId,
    ) -> Option<bool> {
        let owner = game.object(source)?.owner;
        Some(defending_player != owner)
    }
}

/// "This creature can't be destroyed by lethal damage unless lethal damage
/// dealt by a single source is marked on it." (Ogre Enforcer); the state-based
/// lethal-damage check consults the per-source marked damage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LethalDamageMustBeFromSingleSource;

impl StaticAbilityKind for LethalDamageMustBeFromSingleSource {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::LethalDamageMustBeFromSingleSource
    }

    fn display(&self) -> String {
        "This creature can't be destroyed by lethal damage unless lethal damage dealt by a single source is marked on it.".to_string()
    }
}

/// "This creature can't attack a player it has already attacked this turn."
/// (Port Razer): consults this turn's attack declarations of this object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CantAttackPlayerAlreadyAttackedThisTurn;

impl StaticAbilityKind for CantAttackPlayerAlreadyAttackedThisTurn {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantAttackPlayerAlreadyAttackedThisTurn
    }

    fn display(&self) -> String {
        "This creature can't attack a player it has already attacked this turn.".to_string()
    }

    fn can_attack_specific_defender(
        &self,
        game: &GameState,
        source: ObjectId,
        _controller: PlayerId,
        defending_player: PlayerId,
    ) -> Option<bool> {
        let attacked_already = game
            .turn_store
            .turn_history
            .projected_records()
            .filter_map(|record| {
                record
                    .event
                    .downcast::<crate::events::combat::CreatureAttackedEvent>()
            })
            .any(|attack| {
                attack.attacker == source
                    && attack.target
                        == crate::triggers::event::AttackEventTarget::Player(defending_player)
            });
        Some(!attacked_already)
    }
}

/// "Creatures can't attack a player unless that player cast a spell or put a
/// nontoken permanent onto the battlefield during their last turn."
/// (Arboria): a global restriction read by attack legality for each
/// defending player (see `rules::combat::can_attack_target_with_view`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CreaturesCantAttackPlayersInactiveLastTurn;

impl StaticAbilityKind for CreaturesCantAttackPlayersInactiveLastTurn {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CreaturesCantAttackPlayersInactiveLastTurn
    }

    fn display(&self) -> String {
        "Creatures can't attack a player unless that player cast a spell or put a nontoken permanent onto the battlefield during their last turn.".to_string()
    }
}

/// Whether `player` cast a spell or put a nontoken permanent onto the
/// battlefield during their most recent turn (Arboria).
pub fn player_was_active_during_their_last_turn(
    game: &GameState,
    player: PlayerId,
) -> bool {
    game.last_turn_history_for_player(player).is_some_and(|history| {
        history.spells_cast_by_player(player) > 0
            || history
                .entered_battlefield_snapshots_this_turn()
                .iter()
                .any(|snapshot| {
                    if snapshot.is_token { return false; }
                    // The entering controller can be changed by a replacement.
                    // Use the actor of the move for the exact arrival.
                    let actor = history.projected_records().rev()
                        .filter_map(|record| record.event.downcast::<crate::events::ZoneChangeEvent>())
                        .find(|change| change.is_etb() && change.destination_objects().contains(&snapshot.object_id))
                        .and_then(|change| change.cause.source_controller);
                    actor.unwrap_or(snapshot.controller) == player
                })
    })
}

/// Can't attack unless you've cast a creature spell this turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CantAttackUnlessControllerCastCreatureSpellThisTurn;

impl StaticAbilityKind for CantAttackUnlessControllerCastCreatureSpellThisTurn {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantAttackUnlessControllerCastCreatureSpellThisTurn
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        Some(super::RecipientRule::uniform("can't attack unless you've cast a creature spell this turn"))
    }

    fn apply_restrictions(&self, game: &mut GameState, source: ObjectId, controller: PlayerId) {
        let cast_creature_spell_this_turn = game
            .turn_store
            .turn_history
            .spell_cast_snapshot_history()
            .iter()
            .any(|snapshot| {
                snapshot.controller == controller
                    && snapshot
                        .card_types
                        .contains(&crate::types::CardType::Creature)
            });
        if cast_creature_spell_this_turn {
            return;
        }

        let mut tracker = CantEffectTracker::default();
        Restriction::attack(ObjectFilter::specific(source)).apply(
            game,
            &mut tracker,
            controller,
            Some(source),
            None,
        );
        game.effect_store.cant_effects.merge(tracker);
    }
}

/// Can't attack unless you've cast a noncreature spell this turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CantAttackUnlessControllerCastNonCreatureSpellThisTurn;

impl StaticAbilityKind for CantAttackUnlessControllerCastNonCreatureSpellThisTurn {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantAttackUnlessControllerCastNonCreatureSpellThisTurn
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        Some(super::RecipientRule::uniform("can't attack unless you've cast a noncreature spell this turn"))
    }

    fn apply_restrictions(&self, game: &mut GameState, source: ObjectId, controller: PlayerId) {
        let cast_noncreature_spell_this_turn = game
            .turn_store
            .turn_history
            .spell_cast_snapshot_history()
            .iter()
            .any(|snapshot| {
                snapshot.controller == controller
                    && !snapshot
                        .card_types
                        .contains(&crate::types::CardType::Creature)
            });
        if cast_noncreature_spell_this_turn {
            return;
        }

        let mut tracker = CantEffectTracker::default();
        Restriction::attack(ObjectFilter::specific(source)).apply(
            game,
            &mut tracker,
            controller,
            Some(source),
            None,
        );
        game.effect_store.cant_effects.merge(tracker);
    }
}

/// Can't block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CantBlock;

impl StaticAbilityKind for CantBlock {
    fn compiled_model(&self) -> Option<&super::CompiledStaticAbility> {
        static MODEL: std::sync::LazyLock<super::CompiledStaticAbility> =
            std::sync::LazyLock::new(|| super::CompiledStaticAbility {
                id: Some(StaticAbilityId::CantBlock),
                label: "Can't block".to_owned(),
                payload: ironsmith_core::StaticAbilityPayload::None,
            });
        Some(&MODEL)
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantBlock
    }

    fn display(&self) -> String {
        self.recipient_rule().map(|rule| rule.display()).unwrap_or_default()
    }

    fn recipient_rule(&self) -> Option<super::RecipientRule> {
        Some(super::RecipientRule::uniform("can't block"))
    }

    fn apply_restrictions(&self, game: &mut GameState, source: ObjectId, _controller: PlayerId) {
        let mut tracker = CantEffectTracker::default();
        Restriction::block(ObjectFilter::specific(source)).apply(
            game,
            &mut tracker,
            _controller,
            Some(source),
            None,
        );
        game.effect_store.cant_effects.merge(tracker);
    }
}

// May assign combat damage as though it weren't blocked (Thorn Elemental).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MayAssignDamageAsUnblocked;

impl StaticAbilityKind for MayAssignDamageAsUnblocked {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::MayAssignDamageAsUnblocked
    }

    fn canonical_model(&self) -> Option<super::CompiledStaticAbility> {
        Some(super::CompiledStaticAbility {
            id: Some(StaticAbilityId::MayAssignDamageAsUnblocked),
            label: self.display(),
            payload: ironsmith_core::StaticAbilityPayload::None,
        })
    }

    fn may_generate_continuous_effects(&self) -> bool {
        false
    }

    fn display(&self) -> String {
        "You may have this creature assign its combat damage as though it weren't blocked".to_string()
    }

    /// The ability's "you" is the controller of the creature that has it.
    fn recipient_reading(&self, recipient: &str, singular: bool) -> Option<super::RecipientReading> {
        // Several creatures each keep the ability as their own ("Creatures
        // you control with trample have \"You may have this creature ...\"").
        singular.then(|| super::RecipientReading {
            sentence: format!(
                "{recipient}'s controller may have it assign its combat damage as though it weren't blocked"
            ),
            subject_led: true,
        })
    }
}

// Assigns combat damage as though it weren't blocked (Outmaneuver).
define_combat_ability!(
    AssignsDamageAsUnblocked,
    AssignsDamageAsUnblocked,
    "This creature assigns its combat damage as though it weren't blocked"
);

// "If this creature is unblocked, you may have it assign its combat damage to
// a creature defending player controls." (Cunning Giant)
define_combat_ability!(
    MayAssignUnblockedDamageToDefendingCreature,
    MayAssignUnblockedDamageToDefendingCreature,
    "If this creature is unblocked, you may have it assign its combat damage to a creature defending player controls"
);

// "You may assign this creature's combat damage divided as you choose among
// defending player and/or any number of creatures they control." (Butcher Orgg)
define_combat_ability!(
    MayDivideCombatDamageAmongDefendingPlayerAndCreatures,
    MayDivideCombatDamageAmongDefendingPlayerAndCreatures,
    "You may assign this creature's combat damage divided as you choose among defending player and/or any number of creatures they control"
);

define_combat_ability!(
    YouAssignCombatDamageOfCreaturesAttackingYou,
    YouAssignCombatDamageOfCreaturesAttackingYou,
    "Rather than the attacking player, you assign the combat damage of each creature attacking you. You can divide that creature's combat damage as you choose among any of the creatures blocking it"
);

define_combat_ability!(
    ThisCreatureAssignsCombatDamageUsingToughness,
    ThisCreatureAssignsCombatDamageUsingToughness,
    "This creature assigns combat damage equal to its toughness rather than its power"
);

define_combat_ability!(
    CreaturesAssignCombatDamageUsingToughness,
    CreaturesAssignCombatDamageUsingToughness,
    "Each creature assigns combat damage equal to its toughness rather than its power"
);

define_combat_ability!(
    CreaturesYouControlAssignCombatDamageUsingToughness,
    CreaturesYouControlAssignCombatDamageUsingToughness,
    "Each creature you control assigns combat damage equal to its toughness rather than its power"
);

define_combat_ability!(
    LethalDamageToCreaturesYouControlUsesPower,
    LethalDamageToCreaturesYouControlUsesPower,
    "Lethal damage dealt to creatures you control is determined by their power rather than their toughness"
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::CardBuilder;
    use crate::ids::CardId;
    use crate::object::CounterType;
    use crate::types::{CardType, Subtype};
    use crate::zone::Zone;

    #[test]
    fn typed_attack_cost_preserves_phyrexian_choices_and_target_scope() {
        fn collected_cost(
            game: &mut GameState,
            source: ObjectId,
            ability: &AttackCost,
            attacker: ObjectId,
            target: &crate::combat_state::AttackTarget,
        ) -> Option<crate::cost::TotalCost> {
            *game.object_mut(source).unwrap().abilities_mut() =
                vec![crate::ability::Ability::static_ability(
                    super::super::StaticAbility::new(ability.clone()),
                )];
            game.refresh_continuous_state().expect("test continuous state refresh succeeds");
            let view = crate::derived_view::DerivedGameView::new(game);
            imposed_attack_costs_for_target(game, attacker, target, &view)
                .first()
                .map(|cost| cost.cost.clone())
        }

        use crate::combat_state::AttackTarget;
        use crate::mana::{ManaCost, ManaSymbol};
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let carol = PlayerId::from_index(2);
        let creature = CardBuilder::new(CardId::new(), "Attacker")
            .card_types(vec![CardType::Creature])
            .build();
        let attacker = game.create_object_from_card(&creature, alice, Zone::Battlefield);
        let permanent = CardBuilder::new(CardId::new(), "Tax")
            .card_types(vec![CardType::Artifact])
            .build();
        let source = game.create_object_from_card(&permanent, bob, Zone::Battlefield);
        let walker = CardBuilder::new(CardId::new(), "Walker")
            .card_types(vec![CardType::Planeswalker])
            .build();
        let bob_walker = game.create_object_from_card(&walker, bob, Zone::Battlefield);
        let carol_walker = game.create_object_from_card(&walker, carol, Zone::Battlefield);
        let cost = crate::cost::TotalCost::from_costs(vec![crate::costs::Cost::mana(
            ManaCost::from_pips(vec![vec![ManaSymbol::White, ManaSymbol::Life(2)]]),
        )]);
        let mut ability = AttackCost {
            attackers: ObjectFilter::creature(),
            covers_planeswalkers: false,
            cost: cost.clone(),
            display_text: "Attack tax".into(),
            planeswalkers_only: false,
        };
        assert_eq!(
            collected_cost(
                &mut game,
                source,
                &ability,
                attacker,
                &AttackTarget::Player(bob)
            ),
            Some(cost.clone())
        );
        assert!(
            collected_cost(
                &mut game,
                source,
                &ability,
                attacker,
                &AttackTarget::Player(carol)
            )
            .is_none()
        );
        assert!(
            collected_cost(
                &mut game,
                source,
                &ability,
                attacker,
                &AttackTarget::Planeswalker(bob_walker)
            )
            .is_none()
        );
        ability.covers_planeswalkers = true;
        assert_eq!(
            collected_cost(
                &mut game,
                source,
                &ability,
                attacker,
                &AttackTarget::Planeswalker(bob_walker)
            ),
            Some(cost)
        );
        assert!(
            collected_cost(
                &mut game,
                source,
                &ability,
                attacker,
                &AttackTarget::Planeswalker(carol_walker)
            )
            .is_none()
        );
        // The attacker predicate is evaluated relative to the tax controller.
        ability.attackers = ObjectFilter::creature().you_control();
        assert!(
            collected_cost(
                &mut game,
                source,
                &ability,
                attacker,
                &AttackTarget::Player(bob)
            )
            .is_none()
        );
        assert!(
            collected_cost(
                &mut game,
                source,
                &ability,
                source,
                &AttackTarget::Player(bob)
            )
            .is_none()
        );
    }

    #[test]
    fn test_unblockable() {
        let unblockable = Unblockable;
        assert_eq!(unblockable.id(), StaticAbilityId::Unblockable);
        assert!(unblockable.is_unblockable());
    }

    #[test]
    fn test_cant_attack() {
        let cant_attack = CantAttack;
        assert_eq!(cant_attack.id(), StaticAbilityId::CantAttack);
        assert_eq!(cant_attack.display(), "Can't attack");
    }

    #[test]
    fn test_cant_attack_unless_cast_creature_spell_this_turn() {
        let ability = CantAttackUnlessControllerCastCreatureSpellThisTurn;
        assert_eq!(
            ability.id(),
            StaticAbilityId::CantAttackUnlessControllerCastCreatureSpellThisTurn
        );
        assert_eq!(
            ability.display(),
            "Can't attack unless you've cast a creature spell this turn"
        );
    }

    #[test]
    fn test_cant_attack_unless_cast_noncreature_spell_this_turn() {
        let ability = CantAttackUnlessControllerCastNonCreatureSpellThisTurn;
        assert_eq!(
            ability.id(),
            StaticAbilityId::CantAttackUnlessControllerCastNonCreatureSpellThisTurn
        );
        assert_eq!(
            ability.display(),
            "Can't attack unless you've cast a noncreature spell this turn"
        );
    }

    #[test]
    fn test_cant_attack_unless_condition_id_and_display() {
        let ability = CantAttackUnlessCondition::new(
            CantAttackUnlessConditionSpec::DefendingPlayerCondition(
                DefendingPlayerAttackCondition::IsPoisoned,
            ),
            "Can't attack unless defending player is poisoned",
        );
        assert_eq!(ability.id(), StaticAbilityId::CantAttackUnlessCondition);
        assert_eq!(
            ability.display(),
            "Can't attack unless defending player is poisoned"
        );
    }

    #[test]
    fn test_cant_attack_unless_condition_monarch_defender_check() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let ability = CantAttackUnlessCondition::new(
            CantAttackUnlessConditionSpec::DefendingPlayerCondition(
                DefendingPlayerAttackCondition::IsMonarch,
            ),
            "Can't attack unless defending player is the monarch",
        );
        assert_eq!(
            ability.can_attack_specific_defender(&game, ObjectId::new(), alice, bob),
            Some(false)
        );
        game.set_monarch(Some(bob))
            .expect("checked designation/departure fixture");
        assert_eq!(
            ability.can_attack_specific_defender(&game, ObjectId::new(), alice, bob),
            Some(true)
        );
    }

    #[test]
    fn test_cant_attack_unless_condition_counter_attack_mana_requirement() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let source_card = CardBuilder::new(CardId::new(), "Counter Creature")
            .card_types(vec![CardType::Creature])
            .build();
        let source_id = game.create_object_from_card(&source_card, alice, Zone::Battlefield);
        game.object_mut(source_id)
            .expect("source should exist")
            .add_counters(CounterType::PlusOnePlusOne, 3);

        let ability = CantAttackUnlessCondition::new(
            CantAttackUnlessConditionSpec::AttackCost(
                AttackCostCondition::PayGenericPerSourceCounter {
                    counter_type: CounterType::PlusOnePlusOne,
                    amount_per_counter: 1,
                },
            ),
            "Can't attack unless you pay {1} for each +1/+1 counter on it",
        );
        assert_eq!(
            ability.generic_attack_mana_cost_for_source(&game, source_id, alice),
            Some(3)
        );
    }

    #[test]
    fn test_must_attack() {
        let must_attack = MustAttack;
        assert_eq!(must_attack.id(), StaticAbilityId::MustAttack);
        assert_eq!(must_attack.display(), "Attacks each combat if able");
    }

    #[test]
    fn test_max_creatures_can_attack_each_combat() {
        let cap = MaxCreaturesCanAttackEachCombat::new(2);
        assert_eq!(cap.id(), StaticAbilityId::MaxCreaturesCanAttackEachCombat);
        assert_eq!(cap.max_creatures_can_attack_each_combat(), Some(2));
    }

    #[test]
    fn test_max_creatures_can_attack_you_each_combat() {
        let cap = MaxCreaturesCanAttackYouEachCombat::new(2);
        assert_eq!(
            cap.id(),
            StaticAbilityId::MaxCreaturesCanAttackYouEachCombat
        );
        assert_eq!(cap.max_creatures_can_attack_you_each_combat(), Some(2));
    }

    #[test]
    fn test_max_creatures_can_block_each_combat() {
        let cap = MaxCreaturesCanBlockEachCombat::new(1);
        assert_eq!(cap.id(), StaticAbilityId::MaxCreaturesCanBlockEachCombat);
        assert_eq!(cap.max_creatures_can_block_each_combat(), Some(1));
    }

    #[test]
    fn test_collective_restraint_attack_tax_id_and_display() {
        let ability =
            CantAttackYouUnlessControllerPaysPerAttackerBasicLandTypesAmongLandsYouControl;
        assert_eq!(
            ability.id(),
            StaticAbilityId::CantAttackYouUnlessControllerPaysPerAttackerBasicLandTypesAmongLandsYouControl
        );
        assert!(
            ability
                .display()
                .to_ascii_lowercase()
                .contains("basic land types among lands you control")
        );
    }

    #[test]
    fn test_collective_restraint_attack_tax_domain_value() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let bob = PlayerId::from_index(1);

        let plains = CardBuilder::new(CardId::new(), "Plains")
            .card_types(vec![CardType::Land])
            .subtypes(vec![Subtype::Plains])
            .build();
        let island = CardBuilder::new(CardId::new(), "Island")
            .card_types(vec![CardType::Land])
            .subtypes(vec![Subtype::Island])
            .build();

        let plains_id = game.create_object_from_card(&plains, bob, Zone::Battlefield);
        let _island_id = game.create_object_from_card(&island, bob, Zone::Battlefield);

        let ability =
            CantAttackYouUnlessControllerPaysPerAttackerBasicLandTypesAmongLandsYouControl;
        let tax = ability
            .generic_attack_tax_per_attacker_against_you(&game, plains_id, bob)
            .expect("collective restraint tax should resolve");
        assert_eq!(tax, 2);
    }

    #[test]
    fn test_fixed_attack_tax_id_display_and_value() {
        let ability = CantAttackYouUnlessControllerPaysPerAttacker::new(2);
        assert_eq!(
            ability.id(),
            StaticAbilityId::CantAttackYouUnlessControllerPaysPerAttacker
        );
        assert!(
            ability
                .display()
                .contains("controller pays {2} for each creature they control")
        );

        let game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let bob = PlayerId::from_index(1);
        let tax = ability
            .generic_attack_tax_per_attacker_against_you(&game, ObjectId::new(), bob)
            .expect("fixed attack tax should resolve");
        assert_eq!(tax, 2);
        assert!(ability.generic_attack_tax_applies_to(AttackTaxTargetKind::Player));
        assert!(!ability.generic_attack_tax_applies_to(AttackTaxTargetKind::Planeswalker));
        assert!(!ability.generic_attack_tax_applies_to(AttackTaxTargetKind::Battle));

        let inclusive = CantAttackYouOrPlaneswalkersUnlessControllerPaysPerAttacker::new(2);
        assert!(inclusive.generic_attack_tax_applies_to(AttackTaxTargetKind::Player));
        assert!(inclusive.generic_attack_tax_applies_to(AttackTaxTargetKind::Planeswalker));
        assert!(!inclusive.generic_attack_tax_applies_to(AttackTaxTargetKind::Battle));
    }
}

/// A continuous goad grant that follows the current matching set and source controller.
#[derive(Debug, Clone, PartialEq)]
pub struct GoadMatching {
    pub filter: crate::target::ObjectFilter,
}

impl StaticAbilityKind for GoadMatching {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::GoadMatching
    }
    fn display(&self) -> String {
        "Matching permanents are goaded".into()
    }
    fn goads_matching(&self) -> Option<&crate::target::ObjectFilter> {
        Some(&self.filter)
    }
}

/// "If <trigger> attacks, <required> attack if able." (Viashino Bey, War's
/// Toll, Magnetic Web). The requirement exists only for an attack declaration
/// in which a creature matching `trigger` attacks (CR 508.1d); declaration
/// validation fixes that set from the proposed declaration.
#[derive(Debug, Clone, PartialEq)]
pub struct ConditionalAttackRequirement {
    pub trigger: crate::target::ObjectFilter,
    pub required: crate::target::ObjectFilter,
}

impl StaticAbilityKind for ConditionalAttackRequirement {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ConditionalAttackRequirement
    }
    fn display(&self) -> String {
        let mut required = self.required.description();
        // The requirement binds every matching creature (CR 508.1d): "all
        // creatures you control attack if able" (Viashino Bey).
        if ironsmith_core::semantic_audit::semantic_audit_active()
            && let Some(rest) = required.strip_prefix("a creature")
            && (rest.is_empty() || rest.starts_with(" you control") || rest.starts_with(" an opponent controls"))
        {
            required = format!("all creatures{rest}");
        }
        // Attacks are declared by the active player (CR 508.1a): when the
        // trigger is an opponent's creature, "the active player" is that
        // opponent ("all creatures that opponent controls", War's Toll).
        if ironsmith_core::semantic_audit::semantic_audit_active()
            && self.required.controller == Some(crate::target::PlayerFilter::Active)
            && self.trigger.controller == Some(crate::target::PlayerFilter::Opponent)
            && self.required.card_types == [crate::types::CardType::Creature]
        {
            let mut base = self.required.clone();
            base.controller = None;
            base.zone = Some(Zone::Battlefield);
            if base == ObjectFilter::creature() || {
                let mut plain = ObjectFilter::creature();
                plain.union_surface = base.union_surface.clone();
                base == plain
            } {
                required = "all creatures that opponent controls".to_string();
            }
        }
        // The source itself joins the attack it watches: "this creature
        // also attacks if able" (Ekundu Cyclops).
        if self.required.source {
            return format!(
                "If {} attacks, {required} also attacks if able",
                self.trigger.description()
            );
        }
        format!(
            "If {} attacks, {} attack if able",
            self.trigger.description(),
            required
        )
    }
    fn conditional_attack_requirement(
        &self,
    ) -> Option<(&crate::target::ObjectFilter, &crate::target::ObjectFilter)> {
        Some((&self.trigger, &self.required))
    }
}

#[cfg(test)]
mod replacement_attack_zone_cost_owner_contract_tests {
    use super::*;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::effect::{Effect, Value};
    use crate::ids::CardId;
    use crate::replacement::{ReplacementAction, ReplacementEffect};
    use crate::target::ChooseSpec;
    use crate::types::CardType;
    fn check(sacrifice: bool, mode: u8) {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let artifact = CardBuilder::new(CardId::new(), "Cost source")
            .card_types(vec![CardType::Artifact])
            .build();
        let source = game.create_object_from_card(&artifact, alice, Zone::Battlefield);
        let replacement = game.create_object_from_card(&artifact, bob, Zone::Battlefield);
        let card = CardBuilder::new(CardId::new(), "Cost victim")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let originals = (0..2)
            .map(|_| game.create_object_from_card(&card, alice, Zone::Battlefield))
            .collect::<Vec<_>>();
        let stable = originals
            .iter()
            .map(|id| game.object(*id).unwrap().stable_id)
            .collect::<Vec<_>>();
        let destination = if sacrifice {
            Zone::Graveyard
        } else {
            Zone::Hand
        };
        let action = match mode {
            1 => ReplacementAction::Additionally(vec![
                Effect::gain_life(3),
                Effect::lose_life(Value::X),
            ]),
            2 => ReplacementAction::Additionally(vec![Effect::new(
                crate::effects::PutCountersEffect::new(
                    CounterType::PlusOnePlusOne,
                    1,
                    ChooseSpec::tagged("it"),
                ),
            )]),
            3 => ReplacementAction::Prevent,
            4 => ReplacementAction::ChangeDestination(Zone::Exile),
            5 => ReplacementAction::Instead(vec![Effect::gain_life(3)]),
            _ => ReplacementAction::Additionally(vec![Effect::gain_life(3)]),
        };
        let shield = game.effect_store.replacement_effects.add_one_shot_effect(
            ReplacementEffect::with_matcher(
                replacement,
                bob,
                crate::events::zones::matchers::WouldChangeZoneMatcher::new(
                    ObjectFilter::specific(originals[0]),
                    Some(Zone::Battlefield),
                    Some(destination),
                ),
                action,
            ),
        );
        game.take_pending_trigger_events();
        let ids = game.next_object_id_counter();
        let objects = game.objects_in_deterministic_order().len();
        let result = if sacrifice {
            CantAttackUnlessCondition::pay_sacrifice_attack_cost(
                &mut game,
                source,
                alice,
                2,
                &ObjectFilter::creature(),
            )
        } else {
            CantAttackUnlessCondition::pay_return_permanents_attack_cost(
                &mut game,
                source,
                alice,
                &ObjectFilter::creature(),
                2,
            )
        };
        if mode == 1 {
            assert!(result.is_err(), "surface replacement program error");
            assert!(result.unwrap_err().contains('X'));
            assert!(originals.iter().all(|id| {
                game.object(*id)
                    .is_some_and(|object| object.zone == Zone::Battlefield)
            }));
            assert_eq!(game.player(bob).unwrap().life, 20);
            assert_eq!(game.next_object_id_counter(), ids);
            assert_eq!(game.objects_in_deterministic_order().len(), objects);
            assert!(
                game.effect_store
                    .replacement_effects
                    .get_effect(shield)
                    .is_some()
            );
            assert!(game.take_pending_trigger_events().is_empty());
            return;
        }
        assert!(
            result.is_ok(),
            "legally started payment remains paid through replacement"
        );
        for (index, id) in stable.iter().enumerate() {
            let arrival = game
                .objects_in_deterministic_order()
                .into_iter()
                .find(|object| object.stable_id == *id)
                .unwrap();
            assert_eq!(
                arrival.zone,
                if index == 0 {
                    match mode {
                        3 | 5 => Zone::Battlefield,
                        4 => Zone::Exile,
                        _ => destination,
                    }
                } else {
                    destination
                }
            );
            if mode == 2 && index == 0 {
                assert_eq!(
                    game.counter_count(arrival.id, CounterType::PlusOnePlusOne),
                    1
                );
            }
        }
        assert_eq!(game.player(alice).unwrap().life, 20);
        assert_eq!(
            game.player(bob).unwrap().life,
            if mode == 0 || mode == 5 { 23 } else { 20 }
        );
        assert!(
            game.effect_store
                .replacement_effects
                .get_effect(shield)
                .is_none()
        );
        assert_eq!(
            game.turn_store
                .turn_history
                .event_kind_count(crate::events::EventKind::Sacrifice),
            if sacrifice {
                if mode == 3 || mode == 5 { 1 } else { 2 }
            } else {
                0
            }
        );
    }
    #[test]
    fn sacrifice_additions_after_payment() {
        check(true, 0);
    }
    #[test]
    fn sacrifice_error_restores_payment() {
        check(true, 1);
    }
    #[test]
    fn sacrifice_addition_binds_arrival() {
        check(true, 2);
    }
    #[test]
    fn sacrifice_prevented_cost_still_paid() {
        check(true, 3);
    }
    #[test]
    fn sacrifice_redirected_cost_still_paid() {
        check(true, 4);
    }
    #[test]
    fn sacrifice_instead_cost_still_paid() {
        check(true, 5);
    }
    #[test]
    fn return_additions_after_payment() {
        check(false, 0);
    }
    #[test]
    fn return_error_restores_payment() {
        check(false, 1);
    }
    #[test]
    fn return_addition_binds_arrival() {
        check(false, 2);
    }
    #[test]
    fn return_prevented_cost_still_paid() {
        check(false, 3);
    }
    #[test]
    fn return_redirected_cost_still_paid() {
        check(false, 4);
    }
    #[test]
    fn return_instead_cost_still_paid() {
        check(false, 5);
    }
}
