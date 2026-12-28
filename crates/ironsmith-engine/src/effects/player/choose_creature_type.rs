//! Choose a creature type and store it on the source object.

use crate::effects::composition::scoped_choice::{select_typed_option, SingleChoicePolicy};
#[cfg(test)]
use crate::decisions::context::SelectOptionsContext;
use crate::effect::EffectOutcome;
use crate::effects::{CostExecutableEffect, CostValidationError, EffectExecutor};
use crate::effects::{ExecutionContext, ExecutionError};
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
use crate::target::PlayerFilter;
use crate::types::{Subtype, SubtypeFamily};

#[derive(Debug, Clone, PartialEq)]
pub struct ChooseCreatureTypeEffect {
    pub chooser: PlayerFilter,
    pub excluded_subtypes: Vec<Subtype>,
    pub family: SubtypeFamily,
    /// Restrict the choice to these subtypes; empty means every type in the family.
    pub allowed_subtypes: Vec<Subtype>,
    pub secretly: bool,
    /// "Note a creature type that hasn't been noted for this Saga": exclude
    /// the source's noted types and add the choice to them.
    pub note_for_source: bool,
}

impl ChooseCreatureTypeEffect {
    pub fn new(chooser: PlayerFilter, excluded_subtypes: Vec<Subtype>) -> Self {
        Self {
            chooser,
            excluded_subtypes,
            allowed_subtypes: Vec::new(),
            secretly: false,
            family: SubtypeFamily::Creature,
            note_for_source: false,
        }
    }

    pub fn for_family(chooser: PlayerFilter, family: SubtypeFamily) -> Self {
        Self {
            chooser,
            excluded_subtypes: Vec::new(),
            allowed_subtypes: Vec::new(),
            secretly: false,
            family,
            note_for_source: false,
        }
    }

    fn subtype_options(&self, game: &GameState, noted: &[Subtype]) -> Vec<Subtype> {
        game.subtypes_in_family(self.family)
            .iter()
            .copied()
            .filter(|subtype| !self.excluded_subtypes.contains(subtype))
            .filter(|subtype| !noted.contains(subtype))
            .filter(|subtype| {
                self.allowed_subtypes.is_empty() || self.allowed_subtypes.contains(subtype)
            })
            .collect()
    }

    fn choose_subtype(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Option<Subtype>, ExecutionError> {
        let chooser =
            crate::effects::helpers::resolve_player_filter_as_chooser(game, &self.chooser, ctx)?;
        let noted = if self.note_for_source {
            game.noted_creature_types_for_source(ctx.source).to_vec()
        } else {
            Vec::new()
        };
        let subtype_options = self.subtype_options(game, &noted);
        if subtype_options.is_empty() {
            return Ok(None);
        }

        let menu = subtype_options.iter().map(|value| (*value, value.to_string())).collect::<Vec<_>>();
        select_typed_option(game, ctx, chooser, &format!("{}choose a {}",
            if self.secretly { "Secretly " } else { "" }, self.family.type_phrase()),
            &menu, SingleChoicePolicy::First)

    }
}

#[derive(Debug)]
struct ChooseSubtypeProposal {
    participant: Option<PlayerId>,
    source: ObjectId,
    subtype: Option<Subtype>,
}

impl crate::effects::SimultaneousEffectProposal for ChooseSubtypeProposal {
    fn commit(
        self: Box<Self>,
        game: &mut GameState,
        _ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        let Some(subtype) = self.subtype else {
            return Ok(EffectOutcome::count(0));
        };
        if let Some(player) = self.participant {
            game.set_participant_subtype(self.source, player, subtype);
        } else {
            game.set_chosen_subtype(self.source, subtype);
        }
        Ok(EffectOutcome::count(1))
    }
}

crate::effect_defaults!(ChooseCreatureTypeEffect => ChooseCreatureTypeEffect;
    EffectStructure, TargetingCapability, ManaProductionCapability, EffectForecast
);

impl crate::effects::CostCapability for ChooseCreatureTypeEffect {
    fn as_cost_executable(&self) -> Option<&dyn CostExecutableEffect> {
        Some(self)
    }
}

impl crate::effects::PreparedActionCapability for ChooseCreatureTypeEffect {
    fn supports_simultaneous_player_action(&self) -> bool {
        !self.secretly && !self.note_for_source
    }

    fn prepare_simultaneous_player_action(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Box<dyn crate::effects::SimultaneousEffectProposal>, ExecutionError> {
        // Collect every player's type choice against the pre-action state in
        // APNAP order, then accumulate the selected types atomically on the
        // shared source during the ForPlayers commit phase.
        Ok(Box::new(ChooseSubtypeProposal {
            participant: if self.chooser == PlayerFilter::IteratedPlayer {
                ctx.iteration.iterated_player
            } else { None },
            source: ctx.source,
            subtype: self.choose_subtype(game, ctx)?,
        }))
    }
}

impl EffectExecutor for ChooseCreatureTypeEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        let Some(chosen) = self.choose_subtype(game, ctx)? else {
            return Ok(EffectOutcome::count(0));
        };
        if self.secretly {
            let chooser = crate::effects::helpers::resolve_player_filter_as_chooser(
                game,
                &self.chooser,
                ctx,
            )?;
            game.set_secret_chosen_subtype(ctx.source, chooser, chosen);
        } else if self.chooser == PlayerFilter::IteratedPlayer
            && let Some(player) = ctx.iteration.iterated_player
        {
            game.set_participant_subtype(ctx.source, player, chosen);
        } else {
            game.set_chosen_subtype(ctx.source, chosen);
        }
        if self.note_for_source {
            game.note_creature_type_for_source(ctx.source, chosen);
        }
        Ok(EffectOutcome::count(1))
    }
}

impl CostExecutableEffect for ChooseCreatureTypeEffect {
    fn can_execute_as_cost(
        &self,
        _game: &GameState,
        _source: ObjectId,
        _controller: PlayerId,
    ) -> Result<(), CostValidationError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decision::DecisionMaker;
    use crate::ids::{ObjectId, PlayerId};

    struct ChooseZombieDm;
    impl DecisionMaker for ChooseZombieDm {
        fn decide_options(
            &mut self,
            _game: &GameState,
            ctx: &crate::decisions::context::SelectOptionsContext,
        ) -> Vec<usize> {
            ctx.options
                .iter()
                .find(|option| option.description.eq_ignore_ascii_case("zombie"))
                .map(|option| vec![option.index])
                .unwrap_or_else(|| vec![0])
        }
    }

    struct ChooseJaceDm;
    impl DecisionMaker for ChooseJaceDm {
        fn decide_options(
            &mut self,
            _game: &GameState,
            ctx: &crate::decisions::context::SelectOptionsContext,
        ) -> Vec<usize> {
            ctx.options
                .iter()
                .find(|option| option.description.eq_ignore_ascii_case("jace"))
                .map(|option| vec![option.index])
                .unwrap_or_else(|| vec![0])
        }
    }

    #[test]
    fn choose_creature_type_effect_stores_selected_type_on_source() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let source = ObjectId::new();
        let mut dm = ChooseZombieDm;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm);

        ChooseCreatureTypeEffect::new(PlayerFilter::You, vec![])
            .execute(&mut game, &mut ctx)
            .expect("choose-creature-type should execute");

        assert_eq!(game.chosen_creature_type(source), Some(Subtype::Zombie));
    }

    #[test]
    fn choose_planeswalker_type_effect_uses_the_family_options_and_generic_store() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let source = ObjectId::new();
        let mut dm = ChooseJaceDm;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm);

        ChooseCreatureTypeEffect::for_family(PlayerFilter::You, SubtypeFamily::Planeswalker)
            .execute(&mut game, &mut ctx)
            .expect("choose-planeswalker-type should execute");

        assert_eq!(game.chosen_subtype(source), Some(Subtype::Jace));
    }
    #[test]
    fn secret_subtype_choice_is_constrained_private_and_source_specific() {
        struct ChooseHuman;
        impl DecisionMaker for ChooseHuman {
            fn decide_options(
                &mut self,
                _game: &GameState,
                ctx: &SelectOptionsContext,
            ) -> Vec<usize> {
                let mut labels = ctx
                    .options
                    .iter()
                    .map(|o| o.description.as_str())
                    .collect::<Vec<_>>();
                labels.sort();
                assert_eq!(labels, ["Goblin", "Human", "Merfolk"]);
                vec![
                    ctx.options
                        .iter()
                        .find(|o| o.description == "Human")
                        .unwrap()
                        .index,
                ]
            }
        }
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = ObjectId::new();
        let other = ObjectId::new();
        game.set_secret_chosen_subtype(other, alice, Subtype::Goblin);
        let mut effect = ChooseCreatureTypeEffect::new(PlayerFilter::You, vec![]);
        effect.allowed_subtypes = vec![Subtype::Human, Subtype::Merfolk, Subtype::Goblin];
        effect.secretly = true;
        let mut dm = ChooseHuman;
        effect
            .execute(
                &mut game,
                &mut ExecutionContext::new(source, alice, &mut dm),
            )
            .unwrap();
        assert_eq!(
            game.secret_chosen_subtype(source, alice),
            Some(Subtype::Human)
        );
        assert_eq!(game.secret_chosen_subtype(source, bob), None);
        assert_eq!(game.chosen_subtype(source), None);
        assert_eq!(game.chosen_subtypes(source), None);
        assert_eq!(
            game.secret_chosen_subtype(other, alice),
            Some(Subtype::Goblin)
        );
        assert_eq!(game.secret_chosen_subtype(ObjectId::new(), alice), None);
    }
}
