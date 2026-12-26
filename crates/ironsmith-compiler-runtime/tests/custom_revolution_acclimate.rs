//! Acclimate's player action chooses from a union without restricting the fallback to targets.
use ironsmith::{GameState, ObjectId, PlayerId, Zone};
use ironsmith::decision::{DecisionMaker, SelectFirstDecisionMaker};
use ironsmith::decisions::context::{BooleanContext, SelectObjectsContext};
use ironsmith_core::custom_subtypes::CustomSubtypeDefinition;
use ironsmith_core::SubtypeFamily;
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
fn card(name: &str, text: &str) -> ironsmith::cards::CardDefinition {
    ironsmith_compiler::with_custom_subtypes(&[CustomSubtypeDefinition {singular:"Weather".into(),plural:"Weather".into(),family:SubtypeFamily::Enchantment}], || {
        ironsmith_compiler::word_claims::with_enforcement_options(true, true, || ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false))
    }).unwrap().unwrap()
}
struct Choose { accept: bool, choice: Option<ObjectId> }
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool { self.accept }
    fn decide_objects(&mut self, game: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(id) = self.choice { if ctx.candidates.iter().any(|c| c.id == id && c.legal) { return vec![id]; } }
        SelectFirstDecisionMaker.decide_objects(game, ctx)
    }
}
