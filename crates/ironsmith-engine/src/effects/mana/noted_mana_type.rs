//! "Note the type of mana spent to pay this activation cost" and "Add one
//! mana of this artifact's last noted type".

use crate::effect::EffectOutcome;
use crate::effects::EffectExecutor;
use crate::effects::{ExecutionContext, ExecutionError};
use crate::game_state::GameState;
use crate::mana::ManaSymbol;

pub type NoteActivationManaTypeEffect = ironsmith_core::NoteActivationManaTypeEffect;
pub type NoteActivationManaPaymentEffect = ironsmith_core::NoteActivationManaPaymentEffect;
pub type AddManaOfNotedTypeEffect = ironsmith_core::AddManaOfNotedTypeEffect;
pub type NoteTriggeringCreatureTypeEffect = ironsmith_core::NoteTriggeringCreatureTypeEffect;

const MANA_TYPES: [ManaSymbol; 6] = [
    ManaSymbol::White,
    ManaSymbol::Blue,
    ManaSymbol::Black,
    ManaSymbol::Red,
    ManaSymbol::Green,
    ManaSymbol::Colorless,
];

crate::effect_defaults!(NoteActivationManaPaymentEffect => NoteActivationManaPaymentEffect;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl EffectExecutor for NoteActivationManaPaymentEffect {
    fn execute(&self, game: &mut GameState, ctx: &mut ExecutionContext) -> Result<EffectOutcome, ExecutionError> {
        game.note_mana_payment_for_source(ctx.source, ctx.mana.activation_payment.clone());
        Ok(EffectOutcome::count(1))
    }
}

crate::effect_defaults!(NoteActivationManaTypeEffect => NoteActivationManaTypeEffect;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl EffectExecutor for NoteActivationManaTypeEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        let payment = &ctx.mana.activation_payment;
        let mut spent = MANA_TYPES
            .iter()
            .copied()
            .filter(|symbol| payment.amount(*symbol) > 0);
        // A type is noted only when the payment had exactly one type of mana
        // (the printed cost is a single generic mana).
        let (Some(symbol), None) = (spent.next(), spent.next()) else {
            return Ok(EffectOutcome::count(0));
        };
        game.note_mana_type_for_source(ctx.source, symbol);
        Ok(EffectOutcome::count(1))
    }
}

crate::effect_defaults!(AddManaOfNotedTypeEffect => AddManaOfNotedTypeEffect;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, EffectForecast
);

impl crate::effects::ManaProductionCapability for AddManaOfNotedTypeEffect {
    fn mana_production(&self) -> Option<crate::mana_payment::program::ManaProduction<'_>> {
        use crate::mana_payment::program::ManaProduction;
        Some(ManaProduction::NotedType {
            use_noted_amount: self.use_noted_amount,
            amount: &self.amount,
            player: &self.player,
        })
    }

    fn directly_produces_mana(&self) -> bool {
        true
    }

    fn producible_mana_symbols(
        &self,
        game: &GameState,
        source: crate::ids::ObjectId,
        _controller: crate::ids::PlayerId,
    ) -> Option<Vec<ManaSymbol>> {
        Some(
            if self.use_noted_amount {
                game.noted_mana_payment_for_source(source).map(crate::mana_payment::program::pool_symbols).unwrap_or_default()
            } else {
                game.noted_mana_type_for_source(source).into_iter().collect()
            },
        )
    }
}

impl EffectExecutor for AddManaOfNotedTypeEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        use super::production_resolution::{execute_production, ManaOutputProjection, ManaChoiceMenu};
        let production = crate::mana_payment::program::ManaProduction::NotedType {
            use_noted_amount: self.use_noted_amount, amount: &self.amount, player: &self.player,
        };
        execute_production(production, game, ctx, ManaOutputProjection::AuthoredCount, ManaChoiceMenu::AvailableColors)
    }
}

crate::effect_defaults!(NoteTriggeringCreatureTypeEffect => NoteTriggeringCreatureTypeEffect;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl EffectExecutor for NoteTriggeringCreatureTypeEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        use crate::effects::composition::scoped_choice::{select_typed_option, SingleChoicePolicy};
        // "its creature types": the triggering object's types as it triggered.
        let subtypes = match ctx.get_tagged("triggering") {
            Some(snapshot) => snapshot.subtypes.clone(),
            None => ctx
                .triggering_event
                .as_ref()
                .and_then(|event| event.object_id())
                .and_then(|id| game.object(id))
                .map(|object| object.subtypes.iter().copied().collect::<Vec<_>>())
                .unwrap_or_default(),
        };
        let noted = game.noted_creature_types_for_source(ctx.source);
        let mut options = Vec::new();
        for subtype in subtypes {
            if subtype.is_creature_type() && !noted.contains(&subtype) && !options.contains(&subtype)
            {
                options.push(subtype);
            }
        }
        if options.is_empty() {
            return Ok(EffectOutcome::count(0));
        }
        let menu = options
            .iter()
            .map(|subtype| (*subtype, subtype.to_string()))
            .collect::<Vec<_>>();
        let chooser = ctx.controller;
        let Some(subtype) = select_typed_option(
            game,
            ctx,
            chooser,
            "Note a creature type",
            &menu,
            SingleChoicePolicy::First,
        )?
        else {
            return Ok(EffectOutcome::count(0));
        };
        let noted = game.note_creature_type_for_source(ctx.source, subtype);
        Ok(EffectOutcome::count(i64::from(noted)))
    }
}
