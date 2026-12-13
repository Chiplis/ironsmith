//! Unified filter-based grant effect implementation.

use crate::continuous::{EffectSourceType, EffectTarget, Modification};
use crate::effect::EffectOutcome;
use crate::effects::EffectExecutor;
use crate::effects::helpers::resolve_player_filter;
use crate::effects::{ExecutionContext, ExecutionError};
use crate::filter::ObjectFilterExt as _;
use crate::game_state::GameState;
use crate::grant::{GrantDuration, GrantSpec, Grantable};
use crate::grant_registry::GrantSource;
use crate::ids::PlayerId;
use crate::zone::Zone;
pub type GrantBySpecEffect = ironsmith_core::GrantBySpecEffect<GrantSpec, GrantDuration>;

pub(crate) fn next_turn_number_for_player(game: &GameState, player: PlayerId) -> u32 {
    game.next_turn_number_if_player_stayed(player)
}

pub(crate) fn grant_duration_source(
    duration: GrantDuration,
    game: &GameState,
    source: crate::ids::ObjectId,
    player: PlayerId,
) -> GrantSource {
    match duration {
        GrantDuration::UntilEndOfTurn => {
            GrantSource::until_end_of_turn(source, game.turn.turn_number)
        }
        GrantDuration::Forever => GrantSource::Effect {
            source_id: source,
            expires_end_of_turn: u32::MAX,
        },
        GrantDuration::UntilYourNextTurn => {
            GrantSource::until_player_next_turn_start(source, player, game.turn.turn_number)
        }
        GrantDuration::UntilYourNextTurnEnd => GrantSource::until_player_next_turn_end(
            source,
            player,
            next_turn_number_for_player(game, player),
        ),
    }
}

/// Replace each discourse controller/owner reference (a target, the iterated
/// or triggering player, a tagged object's controller/owner) with the concrete
/// player it names in this resolution. Unresolvable references stay as they are.
fn lock_contextual_owner_controller(
    filter: &crate::target::ObjectFilter,
    game: &GameState,
    ctx: &ExecutionContext,
) -> crate::target::ObjectFilter {
    use crate::target::PlayerFilter;
    let mut bound = filter.clone();
    crate::effects::player_reference_binding::walk_filter_references(
        &mut bound,
        crate::effects::player_reference_binding::PlayerReferenceFields::ControllerOwner,
        &mut |player| {
            let contextual = matches!(
                player,
                PlayerFilter::Target(_)
                    | PlayerFilter::AliasedTarget(_)
                    | PlayerFilter::IteratedPlayer
                    | PlayerFilter::DamagedPlayer
                    | PlayerFilter::TaggedPlayer(_)
                    | PlayerFilter::ChosenPlayer
                    | PlayerFilter::TargetPlayerOrControllerOfTarget
                    | PlayerFilter::TargetPlayerOrRelatedPlayerOfTarget(_)
                    | PlayerFilter::ControllerOf(crate::target::ObjectRef::Tagged(_))
                    | PlayerFilter::OwnerOf(crate::target::ObjectRef::Tagged(_))
                    | PlayerFilter::AliasedOwnerOf(crate::target::ObjectRef::Tagged(_))
                    | PlayerFilter::AliasedControllerOf(crate::target::ObjectRef::Tagged(_))
            );
            if contextual && let Ok(id) = resolve_player_filter(game, player, ctx) {
                *player = PlayerFilter::Specific(id);
            }
            Ok::<_, std::convert::Infallible>(())
        },
        &mut |_| Ok(()),
    )
    .unwrap();
    bound
}

crate::effect_defaults!(GrantBySpecEffect => GrantBySpecEffect;
    TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability
);

/// Effect that grants a [`GrantSpec`] to cards matching its filter for a duration.
impl crate::effects::EffectStructure for GrantBySpecEffect {
    fn visit_child_effects(&self, visitor: &mut dyn FnMut(&crate::effect::Effect)) {
        crate::grant::visit_spec_owned_effects(&self.spec, visitor);
    }
}

impl crate::effects::EffectForecast for GrantBySpecEffect {
    fn forecast_children(&self) -> crate::effects::ForecastChildren {
        crate::effects::ForecastChildren::Deferred
    }
}

impl EffectExecutor for GrantBySpecEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        let spec=ctx.bind_definition_scope_grant_spec(self.spec.clone())?;
        if !spec.cast_mana_spend_mode.is_normal() && !matches!(spec.grantable, Grantable::PlayFrom) {
            return Err(ExecutionError::IncompleteEvidence("permission-local mana requires a plain play permission".into()));
        }
        if spec.linked_exile_class_level.is_some() {
            return Err(ExecutionError::IncompleteEvidence("Class-linked permission requires its live static acquisition".into()));
        }
        let player_id = resolve_player_filter(game, &self.player, ctx)?;
        if spec.zone == Zone::Battlefield
            && let Grantable::Ability(ability) = &spec.grantable
        {
            let filter_ctx = game.filter_context_for(player_id, Some(ctx.source));
            let locked_targets: Vec<_> = game
                .battlefield
                .iter()
                .filter_map(|&id| game.object(id))
                .filter(|obj| spec.filter.matches(obj, &filter_ctx, game))
                .map(|obj| obj.id)
                .collect();
            let duration = match self.duration {
                GrantDuration::UntilEndOfTurn => crate::effect::Until::EndOfTurn,
                GrantDuration::Forever => crate::effect::Until::Forever,
                GrantDuration::UntilYourNextTurn => crate::effect::Until::YourNextTurn,
                GrantDuration::UntilYourNextTurnEnd => crate::effect::Until::YourNextTurnEnd,
            };
            let effect = crate::effects::ApplyContinuousEffect::new(
                EffectTarget::Filter(spec.filter.clone()),
                Modification::AddAbility(ability.clone()),
                duration,
            )
            .with_source_type(EffectSourceType::Resolution { locked_targets });
            return effect.execute_child(game, ctx);
        }

        let grant_source = grant_duration_source(self.duration, game, ctx.source, ctx.controller);

        let shared_budget = spec.max_plays.map(|uses| {
            game.effect_store
                .grant_registry
                .create_shared_usage_budget(uses)
        });
        let mut identity = None;
        for spec in spec.zone_specs() {
            // CR 608.2h: "from that player's graveyard" names the player this
            // resolution is talking about; the stored permission keeps naming
            // that player after the resolution context is gone.
            let filter = lock_contextual_owner_controller(&spec.filter, game, ctx);
            game.effect_store.grant_registry.grant_to_filter(
                filter,
                spec.zone,
                player_id,
                spec.grantable.clone(),
                grant_source.clone(),
            );
            if let Some(grant) = game.effect_store.grant_registry.grants.last_mut() {
                // One resolving instruction has one use identity and one total
                // budget across its alternative origins.
                if identity.is_none() {
                    identity = grant.permission_identity.clone();
                }
                grant.permission_identity = identity.clone();
                grant.shared_usage_id = shared_budget;
                grant.cast_this_way_grants = spec.cast_this_way_grants;
                grant.permanent_this_way_grants = spec.permanent_this_way_grants;
                grant.cast_this_way_filter = spec.cast_this_way_filter;
                grant.on_use_effects = spec.on_use_effects;
                grant.usage_limit = spec.usage_limit;
                grant.play_from_constraints.top_card_only = spec.top_card_only;
                grant.play_from_constraints.instant_timing = spec.instant_timing;
                grant.play_from_constraints.may_look_at_top = spec.may_look_at_top;
                grant.play_from_constraints.cast_mana_spend_mode = spec.cast_mana_spend_mode;
                grant.play_from_constraints.max_total_mana_spent = spec.cast_max_total_mana;
            }
        }

        Ok(EffectOutcome::resolved())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::CardBuilder;
    use crate::ids::{CardId, PlayerId};
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::static_abilities::StaticAbility;
    use crate::target::{ObjectFilter, PlayerFilter};
    use crate::types::CardType;
    use crate::zone::Zone;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    #[test]
    fn test_grant_flash_to_spells_in_hand_until_eot() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();

        let sorcery = CardBuilder::new(CardId::from_raw(1), "Test Sorcery")
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Blue]]))
            .card_types(vec![CardType::Sorcery])
            .build();
        let land = CardBuilder::new(CardId::from_raw(2), "Test Land")
            .card_types(vec![CardType::Land])
            .build();
        let sorcery_id = game.create_object_from_card(&sorcery, alice, Zone::Hand);
        let land_id = game.create_object_from_card(&land, alice, Zone::Hand);

        let mut ctx = ExecutionContext::new_default(source, alice);
        let effect = GrantBySpecEffect::new(
            GrantSpec::flash_to_spells(),
            PlayerFilter::You,
            GrantDuration::UntilEndOfTurn,
        );
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);

        let flash = StaticAbility::flash();
        assert!(game.effect_store.grant_registry.card_has_granted_ability(
            &game,
            sorcery_id,
            Zone::Hand,
            alice,
            &flash,
        ));
        assert!(!game.effect_store.grant_registry.card_has_granted_ability(
            &game,
            land_id,
            Zone::Hand,
            alice,
            &flash,
        ));
    }

    #[test]
    fn test_grant_flash_to_spells_in_hand_until_next_turn() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();

        let sorcery = CardBuilder::new(CardId::from_raw(3), "Test Sorcery")
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Blue]]))
            .card_types(vec![CardType::Sorcery])
            .build();
        let sorcery_id = game.create_object_from_card(&sorcery, alice, Zone::Hand);

        let mut ctx = ExecutionContext::new_default(source, alice);
        let effect = GrantBySpecEffect::new(
            GrantSpec::flash_to_spells_matching(ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                card_types: vec![CardType::Sorcery],
                ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::default())
            })),
            PlayerFilter::You,
            GrantDuration::UntilYourNextTurnEnd,
        );
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
        assert_eq!(game.effect_store.grant_registry.grants.len(), 1);
        assert_eq!(
            game.effect_store.grant_registry.grants[0].source,
            GrantSource::until_player_next_turn_end(source, alice, 3)
        );

        let flash = StaticAbility::flash();
        assert!(game.effect_store.grant_registry.card_has_granted_ability(
            &game,
            sorcery_id,
            Zone::Hand,
            alice,
            &flash,
        ));

        game.turn.turn_number = 4;
        assert!(!game.effect_store.grant_registry.card_has_granted_ability(
            &game,
            sorcery_id,
            Zone::Hand,
            alice,
            &flash,
        ));
    }
}
