//! Redirect the next N damage from this source to a chosen target.

use crate::effect::{EffectOutcome, Value};
use crate::effects::EffectExecutor;
use crate::effects::helpers::{
    resolve_objects_for_effect, resolve_player_from_spec, resolve_value,
};
use crate::effects::{ExecutionContext, ExecutionError};
use crate::events::DamageTarget;
use crate::events::damage::matchers::DamageToSelfMatcher;
use crate::events::traits::{EventKind, GameEventType, ReplacementMatcher};
use crate::game_state::GameState;
use crate::replacement::{RedirectTarget, RedirectWhich, ReplacementAction, ReplacementEffect};
use crate::target::ChooseSpec;

#[derive(Debug, Clone, PartialEq)]
pub enum RedirectNextDamageDestination {
    Controller,
    TargetObject,
}

/// "The next N damage that would be dealt to this permanent this turn is dealt to target creature instead."
#[derive(Debug, Clone, PartialEq)]
pub struct RedirectNextDamageToTargetEffect {
    pub amount: Value,
    pub protected_target: Option<ChooseSpec>,
    pub destination: RedirectNextDamageDestination,
    pub destination_target: Option<ChooseSpec>,
    /// Only damage from a source chosen as this resolves is redirected
    /// (CR 609.7a).
    pub source_of_your_choice: bool,
    /// Damage to the controller or to a permanent matching this filter
    /// ("you and/or permanents you control") is redirected.
    pub protect_you_and_permanents: Option<crate::target::ObjectFilter>,
}

impl RedirectNextDamageToTargetEffect {
    pub fn new(amount: impl Into<Value>, target: ChooseSpec) -> Self {
        Self {
            amount: amount.into(),
            protected_target: None,
            destination: RedirectNextDamageDestination::TargetObject,
            destination_target: Some(target),
            source_of_your_choice: false,
            protect_you_and_permanents: None,
        }
    }

    pub fn to_controller(amount: impl Into<Value>, protected_target: ChooseSpec) -> Self {
        Self {
            amount: amount.into(),
            protected_target: Some(protected_target),
            destination: RedirectNextDamageDestination::Controller,
            destination_target: None,
            source_of_your_choice: false,
            protect_you_and_permanents: None,
        }
    }
}

#[derive(Debug, Clone)]
struct DamageToSpecificTargetMatcher {
    target: DamageTarget,
}

impl DamageToSpecificTargetMatcher {
    fn new(target: DamageTarget) -> Self {
        Self { target }
    }
}

impl ReplacementMatcher for DamageToSpecificTargetMatcher {
    fn referenced_objects(&self, objects: &mut Vec<crate::ids::ObjectId>) {
        if let DamageTarget::Object(id) = self.target {
            objects.push(id);
        }
    }

    fn ignores_event_amount(&self) -> bool {
        true
    }

    fn may_match_event_kind(&self, kind: crate::events::EventKind) -> bool {
        matches!(kind, crate::events::EventKind::Damage)
    }


    fn matches_prepared_event(&self, event: &dyn GameEventType, _ctx: &crate::events::context::PreparedEventContext) -> bool {
        if event.event_kind() != EventKind::Damage {
            return false;
        }
        let Some(damage) = crate::events::downcast_event::<crate::events::DamageEvent>(event)
        else {
            return false;
        };
        damage.target == self.target
    }

    fn display(&self) -> String {
        "When damage would be dealt to the chosen target".to_string()
    }
}

/// Damage from one chosen source to the protected recipients: the replacement
/// controller and/or permanents matching a filter, or one specific recipient.
#[derive(Debug, Clone)]
struct DamageFromChosenSourceMatcher {
    source: crate::ids::ObjectId,
    controller: crate::ids::PlayerId,
    permanents: Option<crate::target::ObjectFilter>,
    specific: Option<DamageTarget>,
}

impl ReplacementMatcher for DamageFromChosenSourceMatcher {
    fn referenced_objects(&self, objects: &mut Vec<crate::ids::ObjectId>) {
        objects.push(self.source);
        if let Some(DamageTarget::Object(id)) = self.specific {
            objects.push(id);
        }
    }

    fn ignores_event_amount(&self) -> bool {
        true
    }

    fn may_match_event_kind(&self, kind: EventKind) -> bool {
        kind == EventKind::Damage
    }

    fn matches_prepared_event(
        &self,
        event: &dyn GameEventType,
        ctx: &crate::events::context::PreparedEventContext,
    ) -> bool {
        use crate::filter::ObjectFilterExt as _;
        if event.event_kind() != EventKind::Damage {
            return false;
        }
        let Some(damage) = crate::events::downcast_event::<crate::events::DamageEvent>(event)
        else {
            return false;
        };
        if damage.source != self.source {
            return false;
        }
        if let Some(specific) = &self.specific {
            return damage.target == *specific;
        }
        match &damage.target {
            DamageTarget::Player(player) => *player == self.controller,
            DamageTarget::Object(object) => self.permanents.as_ref().is_some_and(|filter| {
                ctx.game.object(*object).is_some_and(|object| {
                    object.zone == crate::zone::Zone::Battlefield
                        && filter.matches(object, &ctx.filter_ctx, ctx.game)
                })
            }),
        }
    }

    fn display(&self) -> String {
        "When the chosen source would deal damage to a protected recipient".to_string()
    }
}

crate::effect_defaults!(RedirectNextDamageToTargetEffect => RedirectNextDamageToTargetEffect;
    EffectStructure, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl crate::effects::TargetingCapability for RedirectNextDamageToTargetEffect {
    fn get_target_spec(&self) -> Option<&ChooseSpec> {
        // "... to target A ... is dealt to another target B instead": A is
        // declared by a preceding target declaration, so this instruction's
        // own target is B.
        if self.protected_target.is_some()
            && self.destination == RedirectNextDamageDestination::TargetObject
            && self
                .destination_target
                .as_ref()
                .is_some_and(|destination| destination.is_target())
        {
            return self.destination_target.as_ref();
        }
        self.protected_target
            .as_ref()
            .or(self.destination_target.as_ref())
    }

    fn target_description(&self) -> &'static str {
        "damage redirection target"
    }
}

impl EffectExecutor for RedirectNextDamageToTargetEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        let amount = resolve_value(game, &self.amount, ctx)?.max(0) as u32;
        if amount == 0 {
            return Ok(EffectOutcome::resolved());
        }

        let redirect_target = match self.destination {
            RedirectNextDamageDestination::Controller => RedirectTarget::ToController,
            RedirectNextDamageDestination::TargetObject => {
                let target = self
                    .destination_target
                    .as_ref()
                    .ok_or(ExecutionError::InvalidTarget)?;
                // "... is dealt to another target creature, planeswalker, or
                // player instead" (Captain's Maneuver): the destination may be
                // a player.
                match resolve_damage_target_for_effect(game, ctx, target)? {
                    DamageTarget::Object(object) => RedirectTarget::ToObject(object),
                    DamageTarget::Player(player) => RedirectTarget::ToPlayer(player),
                }
            }
        };

        let matcher: Box<dyn ReplacementMatcher> = if self.source_of_your_choice {
            let source = match crate::effects::combat::prevention_helpers::choose_source_of_your_choice(game, ctx) {
                crate::effects::combat::prevention_helpers::SourceChoiceSelection::Chosen(source) => source,
                crate::effects::combat::prevention_helpers::SourceChoiceSelection::NoAvailableSource => {
                    return Ok(EffectOutcome::resolved());
                }
                crate::effects::combat::prevention_helpers::SourceChoiceSelection::NoChoiceMade => {
                    return Ok(EffectOutcome::count(0));
                }
            };
            let specific = match &self.protected_target {
                Some(protected_target) => {
                    Some(resolve_damage_target_for_effect(game, ctx, protected_target)?)
                }
                None if self.protect_you_and_permanents.is_none() => {
                    Some(DamageTarget::Object(ctx.source))
                }
                None => None,
            };
            Box::new(DamageFromChosenSourceMatcher {
                source,
                controller: ctx.controller,
                permanents: self.protect_you_and_permanents.clone(),
                specific,
            })
        } else if let Some(protected_target) = &self.protected_target {
                Box::new(DamageToSpecificTargetMatcher::new(
                    resolve_damage_target_for_effect(game, ctx, protected_target)?,
                ))
            } else {
                Box::new(DamageToSelfMatcher::new())
            };

        let replacement = ReplacementEffect::with_boxed_matcher(
            ctx.source,
            ctx.controller,
            matcher,
            ReplacementAction::RedirectDamageAmount {
                target: redirect_target,
                which: RedirectWhich::First,
                amount,
            },
        );
        crate::effects::ApplyReplacementEffect::one_shot(replacement).execute(game, ctx)?;
        Ok(EffectOutcome::resolved())
    }
}

pub(super) fn resolve_damage_target_for_effect(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    spec: &ChooseSpec,
) -> Result<DamageTarget, ExecutionError> {
    // An ability can resolve after its source left; the redirect's destination
    // identity still refers to that old object. The event owner determines
    // whether damage can actually be redirected there (CR 614.9).
    if matches!(spec.base(), ChooseSpec::Source) { return Ok(DamageTarget::Object(ctx.source)); }
    if matches!(spec.base(), ChooseSpec::SourceController) { return Ok(DamageTarget::Player(ctx.controller)); }
    // Two targets of one instruction (protected and destination) each come
    // from the assignment declared for exactly that spec.
    if let Some(assignment) = ctx.target_assignments.iter().find(|a| a.spec == *spec) {
        // An empty assignment means this recipient became illegal. Never
        // substitute the other recipient just because its type also matches.
        let target = ctx.targets.get(assignment.range.clone())
            .and_then(|targets| targets.first())
            .ok_or(ExecutionError::InvalidTarget)?;
        return match target {
            crate::effects::ResolvedTarget::Object(object) => {
                if game.object(*object).is_some() {
                    Ok(DamageTarget::Object(*object))
                } else {
                    Err(ExecutionError::InvalidTarget)
                }
            }
            crate::effects::ResolvedTarget::Player(player) => Ok(DamageTarget::Player(*player)),
        };
    }
    // A redirection with multiple TargetOnly declarations can execute in
    // the destination's local scope. Recover a distinct protected/source
    // role from its own legal announcement, never from the destination.
    if spec.is_target() {
        let mut matching = ctx.announced_target_assignments.iter().filter(|a| a.spec == *spec);
        if let Some(assignment) = matching.next()
            && matching.next().is_none()
        {
            let (target, _) = ctx.announced_target_slots.get(assignment.range.clone())
                .and_then(|slots| slots.iter().find(|(_, legal)| *legal))
                .ok_or(ExecutionError::InvalidTarget)?;
            return match target {
                crate::effects::ResolvedTarget::Object(object) if game.object(*object).is_some() =>
                    Ok(DamageTarget::Object(*object)),
                crate::effects::ResolvedTarget::Object(_) => Err(ExecutionError::InvalidTarget),
                crate::effects::ResolvedTarget::Player(player) => Ok(DamageTarget::Player(*player)),
            };
        }
    }
    if let Ok(objects) = resolve_objects_for_effect(game, ctx, spec)
        && let Some(object) = objects.into_iter().next()
    {
        return Ok(DamageTarget::Object(object));
    }
    if matches!(
        spec.base(),
        ChooseSpec::Object(_) | ChooseSpec::SpecificObject(_)
    ) {
        return Err(ExecutionError::InvalidTarget);
    }

    resolve_player_from_spec(game, spec, ctx).map(DamageTarget::Player)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::CardBuilder;
    use crate::effects::ResolvedTarget;
    use crate::events::cause::EventCause;
    use crate::ids::{CardId, PlayerId};
    use crate::types::{CardType, Supertype};
    use crate::zone::Zone;

    fn create_creature(
        game: &mut crate::game_state::GameState,
        name: &str,
        controller: PlayerId,
        card_id: u32,
        supertypes: Vec<Supertype>,
    ) -> crate::ids::ObjectId {
        let card = CardBuilder::new(CardId::from_raw(card_id), name)
            .card_types(vec![CardType::Creature])
            .supertypes(supertypes)
            .build();
        game.create_object_from_card(&card, controller, Zone::Battlefield)
    }

    fn vassals_duty_target_spec() -> ChooseSpec {
        ChooseSpec::target(ChooseSpec::Object(
            crate::target::ObjectFilter::creature()
                .with_supertype(Supertype::Legendary)
                .you_control(),
        ))
    }

    #[test]
    fn illegal_redirect_recipient_cannot_borrow_the_other_target() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId(0);
        let survivor = create_creature(&mut game, "Survivor", alice, 81_000, vec![]);
        let spec = ChooseSpec::target(ChooseSpec::Object(crate::target::ObjectFilter::creature()));
        let mut ctx = ExecutionContext::new_default(game.new_object_id(), alice)
            .with_targets(vec![ResolvedTarget::Object(survivor)])
            .with_target_assignments(vec![crate::game_state::TargetAssignment {
                spec: spec.clone(),
                range: 0..0,
            }]);
        assert!(matches!(
            resolve_damage_target_for_effect(&mut game, &mut ctx, &spec),
            Err(ExecutionError::InvalidTarget)
        ));
    }

    #[test]
    fn vassals_duty_redirects_only_next_one_damage_to_controller() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let vassals_duty = CardBuilder::new(CardId::from_raw(81_001), "Vassal's Duty")
            .card_types(vec![CardType::Enchantment])
            .build();
        let source = game.create_object_from_card(&vassals_duty, alice, Zone::Battlefield);
        let protected = create_creature(
            &mut game,
            "Protected Legend",
            alice,
            81_002,
            vec![Supertype::Legendary],
        );
        let damage_source = create_creature(&mut game, "Damage Source", bob, 81_003, Vec::new());

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(protected)]);
        RedirectNextDamageToTargetEffect::to_controller(1, vassals_duty_target_spec())
            .execute(&mut game, &mut ctx)
            .expect("Vassal's Duty replacement should register");

        let processed = crate::events::processing::process_damage_assignments_with_event(
            &mut game,
            damage_source,
            DamageTarget::Object(protected),
            3,
            false,
            EventCause::effect(),
        ).expect("damage test proposal must process successfully");

        let protected_damage: u32 = processed
            .assignments
            .iter()
            .filter(|assignment| assignment.target == DamageTarget::Object(protected))
            .map(|assignment| assignment.amount)
            .sum();
        let controller_damage: u32 = processed
            .assignments
            .iter()
            .filter(|assignment| assignment.target == DamageTarget::Player(alice))
            .map(|assignment| assignment.amount)
            .sum();

        assert_eq!(protected_damage, 2);
        assert_eq!(controller_damage, 1);

        let second = crate::events::processing::process_damage_assignments_with_event(
            &mut game,
            damage_source,
            DamageTarget::Object(protected),
            2,
            false,
            EventCause::effect(),
        ).expect("damage test proposal must process successfully");
        let second_controller_damage: u32 = second
            .assignments
            .iter()
            .filter(|assignment| assignment.target == DamageTarget::Player(alice))
            .map(|assignment| assignment.amount)
            .sum();
        assert_eq!(second_controller_damage, 0, "Vassal's Duty is one-shot");
    }

    #[test]
    fn vassals_duty_does_not_redirect_damage_to_another_creature() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let vassals_duty = CardBuilder::new(CardId::from_raw(81_011), "Vassal's Duty")
            .card_types(vec![CardType::Enchantment])
            .build();
        let source = game.create_object_from_card(&vassals_duty, alice, Zone::Battlefield);
        let protected = create_creature(
            &mut game,
            "Protected Legend",
            alice,
            81_012,
            vec![Supertype::Legendary],
        );
        let other = create_creature(&mut game, "Other Creature", alice, 81_013, Vec::new());
        let damage_source = create_creature(&mut game, "Damage Source", bob, 81_014, Vec::new());

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(protected)]);
        RedirectNextDamageToTargetEffect::to_controller(1, vassals_duty_target_spec())
            .execute(&mut game, &mut ctx)
            .expect("Vassal's Duty replacement should register");

        let processed = crate::events::processing::process_damage_assignments_with_event(
            &mut game,
            damage_source,
            DamageTarget::Object(other),
            3,
            false,
            EventCause::effect(),
        ).expect("damage test proposal must process successfully");
        let other_damage: u32 = processed
            .assignments
            .iter()
            .filter(|assignment| assignment.target == DamageTarget::Object(other))
            .map(|assignment| assignment.amount)
            .sum();
        let controller_damage: u32 = processed
            .assignments
            .iter()
            .filter(|assignment| assignment.target == DamageTarget::Player(alice))
            .map(|assignment| assignment.amount)
            .sum();

        assert_eq!(other_damage, 3);
        assert_eq!(controller_damage, 0);
    }

    #[test]
    fn vassals_duty_rejects_nonlegendary_protected_target() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);

        let vassals_duty = CardBuilder::new(CardId::from_raw(81_021), "Vassal's Duty")
            .card_types(vec![CardType::Enchantment])
            .build();
        let source = game.create_object_from_card(&vassals_duty, alice, Zone::Battlefield);
        let nonlegendary = create_creature(
            &mut game,
            "Nonlegendary Creature",
            alice,
            81_022,
            Vec::new(),
        );

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(nonlegendary)]);
        let err = RedirectNextDamageToTargetEffect::to_controller(1, vassals_duty_target_spec())
            .execute(&mut game, &mut ctx)
            .expect_err("nonlegendary target should not satisfy Vassal's Duty");

        assert_eq!(err, ExecutionError::InvalidTarget);
    }
}
