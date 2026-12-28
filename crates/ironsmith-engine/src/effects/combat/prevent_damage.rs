//! Prevent damage effect implementation.

use super::prevention_helpers::{
    SourceChoiceSelection, choose_source_of_your_choice, register_prevention_shield,
    resolve_prevention_target_from_spec,
};
use crate::effect::{Effect, EffectOutcome, Until, Value};
use crate::effects::EffectExecutor;
use crate::effects::helpers::resolve_value;
use crate::effects::{ExecutionContext, ExecutionError};
use crate::game_state::GameState;
use crate::prevention::DamageFilter;
use crate::target::ChooseSpec;

/// Effect that prevents N damage to a target.
///
/// Creates a prevention shield that prevents the next N damage to the target
/// for the specified duration.
/// Per Rule 615.6, this creates a shield that tracks remaining prevention.
///
/// # Fields
///
/// * `amount` - Amount of damage to prevent
/// * `target` - What to protect
///
/// # Example
///
/// ```ignore
/// // Prevent the next 3 damage to target creature or player
/// let effect = PreventDamageEffect::new(3, ChooseSpec::AnyTarget, Until::EndOfTurn);
///
/// // Prevent the next 2 damage to you
/// let effect = PreventDamageEffect::to_you(2, Until::EndOfTurn);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct PreventDamageEffect {
    /// Amount of damage to prevent.
    pub amount: Value,
    /// What to protect.
    pub target: ChooseSpec,
    /// Duration for the prevention shield.
    pub duration: Until,
    /// Filter for what damage this shield applies to.
    pub damage_filter: DamageFilter,
    /// Effects to run using the amount this shield actually prevented.
    pub follow_up_effects: Vec<Effect>,
    /// Whether the source is chosen as the effect resolves.
    pub source_of_your_choice: bool,
    /// Protect the controller and permanents they control with one shared shield.
    pub protect_you_and_permanents_you_control: bool,
    /// Share the finite shield across all recipients.
    pub protect_all: bool,
    /// Divide `amount` among the targets as announced (CR 601.2d); each
    /// target gets its own shield of its share (CR 615.7).
    pub divided: bool,
}

impl PreventDamageEffect {
    /// Create a new prevent damage effect with explicit duration.
    pub fn new(amount: impl Into<Value>, target: ChooseSpec, duration: Until) -> Self {
        Self {
            amount: amount.into(),
            target,
            duration,
            damage_filter: DamageFilter::all(),
            follow_up_effects: Vec::new(),
            source_of_your_choice: false,
            protect_you_and_permanents_you_control: false,
            protect_all: false,
            divided: false,
        }
    }

    /// Prevent damage to yourself with explicit duration.
    pub fn to_you(amount: impl Into<Value>, duration: Until) -> Self {
        Self::new(amount, ChooseSpec::SourceController, duration)
    }

    /// Prevent damage to target creature or player with explicit duration.
    pub fn any_target(amount: impl Into<Value>, duration: Until) -> Self {
        Self::new(amount, ChooseSpec::AnyTarget, duration)
    }

    /// Set a damage filter for this prevention effect.
    pub fn with_filter(mut self, filter: DamageFilter) -> Self {
        self.damage_filter = filter;
        self
    }

    /// Execute these effects using the amount this shield prevented.
    pub fn with_follow_up_effects(mut self, effects: Vec<Effect>) -> Self {
        self.follow_up_effects = effects;
        self
    }

    /// Protect the controller and permanents they control with one prevention pool.
    pub fn protecting_you_and_permanents_you_control(mut self) -> Self {
        self.protect_you_and_permanents_you_control = true;
        self
    }
}

crate::effect_defaults!(PreventDamageEffect => PreventDamageEffect;
    CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl crate::effects::EffectStructure for PreventDamageEffect {
    fn visit_child_effects(&self, visitor: &mut dyn FnMut(&Effect)) {
        for effect in &self.follow_up_effects {
            visitor(effect);
        }
    }
}

impl crate::effects::TargetingCapability for PreventDamageEffect {
    fn get_target_spec(&self) -> Option<&ChooseSpec> {
        Some(&self.target)
    }

    fn get_target_count(&self) -> Option<crate::effect::ChoiceCount> {
        self.divided.then(|| self.target.count())
    }

    fn get_target_distribution_value(&self) -> Option<&Value> {
        self.divided.then_some(&self.amount)
    }

    fn target_reuse_policy(&self) -> crate::effects::TargetReusePolicy {
        if self.divided {
            crate::effects::TargetReusePolicy::AlwaysDeclareNew
        } else {
            crate::effects::TargetReusePolicy::ReuseCompatiblePrevious
        }
    }

    fn target_description(&self) -> &'static str {
        if self.divided {
            "targets for divided damage prevention"
        } else {
            "target to protect"
        }
    }
}

impl EffectExecutor for PreventDamageEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        if self.divided {
            return self.execute_divided(game, ctx);
        }
        let amount = resolve_value(game, &self.amount, ctx)?.max(0) as u32;
        let mut damage_filter = self.damage_filter.clone();

        if let Some(from_source) = damage_filter.from_source.as_ref()
            && from_source.source
        {
            let mut rest = from_source.clone();
            rest.source = false;
            if rest == crate::target::ObjectFilter::default() {
                damage_filter.from_specific_source = Some(ctx.source);
                damage_filter.from_source = None;
            }
        }

        // "... by <that object>" (Torrent of Lava's granted ability names the
        // spell that granted it): a tagged source reference is bound to its
        // exact object as the shield is created, since the tag isn't
        // available when damage is later dealt.
        if let Some(from_source) = damage_filter.from_source.as_ref()
            && let [reference] = from_source.tagged_constraints.as_slice()
            && reference.relation == crate::target::TaggedOpbjectRelation::IsTaggedObject
        {
            let mut rest = from_source.clone();
            rest.tagged_constraints.clear();
            if rest == crate::target::ObjectFilter::default() {
                let Some(source) = ctx
                    .get_tagged_all(&reference.tag)
                    .and_then(|snapshots| snapshots.first())
                    .map(|snapshot| snapshot.object_id)
                else {
                    // The named source no longer exists to deal damage.
                    return Ok(EffectOutcome::count(0));
                };
                damage_filter.from_specific_source = Some(source);
                damage_filter.from_source = None;
            }
        }

        if self.source_of_your_choice {
            match choose_source_of_your_choice(game, ctx) {
                SourceChoiceSelection::Chosen(source) => {
                    damage_filter.from_specific_source = Some(source);
                }
                SourceChoiceSelection::NoAvailableSource => return Ok(EffectOutcome::resolved()),
                SourceChoiceSelection::NoChoiceMade => return Ok(EffectOutcome::count(0)),
            }
        }

        let protected = if self.protect_all {
            crate::prevention::PreventionTarget::All
        } else if self.protect_you_and_permanents_you_control {
            crate::prevention::PreventionTarget::YouAndPermanentsYouControl
        } else {
            resolve_prevention_target_from_spec(game, &self.target, ctx)?
        };
        // A tagged shield may run with only its own protected target in
        // scope. A targeted rider keeps its independent announcement slot.
        // CR 608.2b: losing the rider's target does not cancel prevention.
        let mut follow_ups = self.follow_up_effects.clone();
        let mut targets = ctx.targets.clone();
        let mut assignments = ctx.target_assignments.clone();
        if !ctx.announced_target_slots.is_empty() && !follow_ups.is_empty() {
            let mut rider_targets = Vec::new();
            let mut rider_assignments = Vec::new();
            let mut available = ctx.announced_target_assignments.iter().collect::<Vec<_>>();
            // A shield and its rider may share a target shape. Reserve the
            // actual protected slot, retaining any separate rider occurrence.
            if self.target.is_target()
                && available.iter().filter(|a| a.spec == self.target).count() > 1
                && let Some(index) = available.iter().position(|a| {
                    a.spec == self.target && ctx.announced_target_slots.get(a.range.clone())
                        .is_some_and(|slots| slots.iter().any(|(target, legal)| *legal && match (target, &protected) {
                            (crate::effects::ResolvedTarget::Object(a), crate::prevention::PreventionTarget::Permanent(b)) => a == b,
                            (crate::effects::ResolvedTarget::Player(a), crate::prevention::PreventionTarget::Player(b)) => a == b,
                            _ => false,
                        }))
                })
            {
                available.remove(index);
            }
            follow_ups.retain(|effect| {
                let Some(spec) = effect.0.get_target_spec().filter(|spec| spec.is_target()) else {
                    return true;
                };
                let Some(index) = available.iter().position(|a| &a.spec == spec) else {
                    return true;
                };
                let slot = available.remove(index);
                let Some(slots) = ctx.announced_target_slots.get(slot.range.clone()) else {
                    return false;
                };
                let start = rider_targets.len();
                rider_targets.extend(slots.iter().filter(|(_, legal)| *legal).map(|(target, _)| target.clone()));
                if start == rider_targets.len() {
                    return false;
                }
                rider_assignments.push(crate::game_state::TargetAssignment {
                    spec: spec.clone(),
                    range: start..rider_targets.len(),
                });
                true
            });
            if !rider_assignments.is_empty() {
                targets = rider_targets;
                assignments = rider_assignments;
            }
        }
        let shield_id = register_prevention_shield(
            game,
            ctx,
            protected,
            Some(amount),
            self.duration.clone(),
            damage_filter,
            follow_ups,
            targets,
            assignments,
        );
        ctx.last_prevention_shield = Some(shield_id);

        Ok(EffectOutcome::resolved())
    }
}

impl PreventDamageEffect {
    /// CR 601.2d / 615.7: one shield per target for its announced share. A
    /// resolution without an announced division (a copy) asks for one now.
    fn execute_divided(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        use crate::effects::helpers::{resolve_objects_from_spec, resolve_players_from_spec};
        use crate::game_state::Target;
        let announced = ctx.take_target_distribution(&self.target);
        let allocations = if let Some(mut announced) = announced {
            // CR 608.2b: retain only this distribution's legal slots. A
            // shrouded permanent can still exist, and the same object may
            // also be a legal target of an unrelated instruction.
            if !ctx.announced_target_slots.is_empty() {
                use crate::effects::ResolvedTarget;
                let slots = ctx.announced_target_slots.get(announced.range.clone())
                    .ok_or_else(|| ExecutionError::IncompleteEvidence(
                        "prevention division exceeds announced target slots".into(),
                    ))?;
                announced.allocations.retain(|(target, _)| {
                    let resolved = match target {
                        Target::Player(id) => ResolvedTarget::Player(*id),
                        Target::Object(id) => ResolvedTarget::Object(*id),
                    };
                    slots.contains(&(resolved, true))
                });
            }
            announced.allocations
        } else {
            let total = resolve_value(game, &self.amount, ctx)?.max(0) as u32;
            let mut targets = Vec::new();
            for player in resolve_players_from_spec(game, &self.target, ctx).unwrap_or_default() {
                targets.push(Target::Player(player));
            }
            for object in resolve_objects_from_spec(game, &self.target, ctx).unwrap_or_default() {
                targets.push(Target::Object(object));
            }
            if total == 0 || targets.is_empty() {
                return Ok(EffectOutcome::count(0));
            }
            let allocations = crate::decisions::make_decision_with_fallback(
                game,
                &mut ctx.decision_maker,
                ctx.controller,
                Some(ctx.source),
                crate::decisions::DistributeSpec::new(ctx.source, total, targets, 1),
                crate::decision::FallbackStrategy::Maximum,
            );
            if ctx.decision_maker.awaiting_choice() {
                return Ok(EffectOutcome::count(0));
            }
            allocations
        };
        let mut shields = 0;
        for (target, amount) in allocations {
            if amount == 0 {
                continue;
            }
            // CR 608.2b: a target that became illegal gets no shield.
            let protected = match target {
                Target::Player(player) => crate::prevention::PreventionTarget::Player(player),
                Target::Object(object) => {
                    if game.object(object).is_none() {
                        continue;
                    }
                    crate::prevention::PreventionTarget::Permanent(object)
                }
            };
            let shield_id = register_prevention_shield(
                game,
                ctx,
                protected,
                Some(amount),
                self.duration.clone(),
                self.damage_filter.clone(),
                self.follow_up_effects.clone(),
                ctx.targets.clone(),
                ctx.target_assignments.clone(),
            );
            ctx.last_prevention_shield = Some(shield_id);
            shields += 1;
        }
        Ok(EffectOutcome::count(shields))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::effects::ResolvedTarget;
    use crate::ids::{CardId, ObjectId, PlayerId};
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::object::Object;
    use crate::types::CardType;
    use crate::zone::Zone;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    fn make_creature_card(card_id: u32, name: &str) -> crate::card::Card {
        CardBuilder::new(CardId::from_raw(card_id), name)
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(2)]]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build()
    }

    fn create_creature(game: &mut GameState, name: &str, controller: PlayerId) -> ObjectId {
        let id = game.new_object_id();
        let card = make_creature_card(id.0 as u32, name);
        let obj = Object::from_card(id, &card, controller, Zone::Battlefield);
        game.add_object(obj);
        id
    }

    #[test]
    fn test_prevent_damage_to_you() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice);
        let effect = PreventDamageEffect::to_you(3, Until::EndOfTurn);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
        assert_eq!(game.effect_store.prevention_effects.shields().len(), 1);
    }

    #[test]
    fn test_prevent_damage_to_creature() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        let creature = create_creature(&mut game, "Bear", alice);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature)]);

        let effect = PreventDamageEffect::any_target(2, Until::EndOfTurn);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
        assert_eq!(game.effect_store.prevention_effects.shields().len(), 1);
    }

    #[test]
    fn test_prevent_damage_to_player() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Player(bob)]);

        let effect = PreventDamageEffect::any_target(5, Until::EndOfTurn);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
        assert_eq!(game.effect_store.prevention_effects.shields().len(), 1);
    }

    #[test]
    fn test_prevent_damage_variable_amount() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice).with_x(7);
        let effect =
            PreventDamageEffect::new(Value::X, ChooseSpec::SourceController, Until::EndOfTurn);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
    }

    #[test]
    fn test_prevent_damage_source() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        let creature = create_creature(&mut game, "Self-protecting", alice);

        let mut ctx = ExecutionContext::new_default(creature, alice);
        let effect = PreventDamageEffect::new(2, ChooseSpec::Source, Until::EndOfTurn);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
    }

    #[test]
    fn test_prevent_damage_clone_box() {
        let effect = PreventDamageEffect::to_you(3, Until::EndOfTurn);
        let cloned = effect.clone_box();
        assert!(format!("{:?}", cloned).contains("PreventDamageEffect"));
    }

    #[test]
    fn follow_up_effects_preserve_target_assignment_ranges() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let spell_source = game.new_object_id();
        let damage_source = create_creature(&mut game, "Damage Source", bob);
        let protected = create_creature(&mut game, "Protected", alice);
        let protected_spec =
            ChooseSpec::target(ChooseSpec::Object(crate::target::ObjectFilter::creature()));
        let follow_up_spec = ChooseSpec::AnyTarget;

        let follow_up = Effect::deal_damage(
            Value::EventValue(crate::effect::EventValueSpec::Amount),
            follow_up_spec.clone(),
        );
        let effect = PreventDamageEffect::new(3, protected_spec.clone(), Until::EndOfTurn)
            .with_follow_up_effects(vec![follow_up]);
        let mut ctx = ExecutionContext::new_default(spell_source, alice)
            .with_targets(vec![
                ResolvedTarget::Object(protected),
                ResolvedTarget::Player(bob),
            ])
            .with_target_assignments(vec![
                crate::game_state::TargetAssignment {
                    spec: protected_spec,
                    range: 0..1,
                },
                crate::game_state::TargetAssignment {
                    spec: follow_up_spec,
                    range: 1..2,
                },
            ]);

        effect
            .execute(&mut game, &mut ctx)
            .expect("prevention shield should register");
        let (remaining, _replaced) = crate::events::processing::process_damage_summary_for_test(
            &mut game,
            damage_source,
            crate::events::DamageTarget::Object(protected),
            2,
            false,
            crate::events::cause::EventCause::effect(),
        );

        assert_eq!(remaining, 0);
        assert_eq!(game.life_total(bob), 18);
        assert_eq!(game.damage_on(protected), 0);
    }
}
