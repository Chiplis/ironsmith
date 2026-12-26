//! Actual MSEM source918, using generic aggregate selection and validated tap.
#[path = "custom_final_next_wave_support.rs"]
mod source_support;
use ironsmith::decision::{
    DecisionMaker, LegalAction, SelectFirstDecisionMaker, compute_legal_actions,
};
use ironsmith::{CardDefinition, GameState, ObjectId, PlayerId, Zone};
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
fn definitions() -> [CardDefinition; 2] {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/custom_mechanics/msem-final-abilities.json"
    ))
    .unwrap();
    let row = fixture["mechanics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "msem-918")
        .unwrap();
    let card = &row["representative_cards"][0];
    source_support::definitions(card).unwrap()
}
struct Choices {
    tappers: Vec<ObjectId>,
    target: ObjectId,
    seen: bool,
}
impl DecisionMaker for Choices {
    fn decide_objects(
        &mut self,
        _: &GameState,
        ctx: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        self.seen = true;
        let constraint = ctx
            .aggregate_constraint
            .as_ref()
            .expect("aggregate bound retained");
        assert_eq!(
            constraint.metric,
            ironsmith_core::ChoiceAggregateMetric::Power
        );
        assert!(
            ctx.candidates
                .iter()
                .filter(|c| c.legal)
                .all(|c| self.tappers.contains(&c.id))
        );
        self.tappers.clone()
    }
    fn decide_targets(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::TargetsContext,
    ) -> Vec<ironsmith::Target> {
        vec![ironsmith::Target::Object(self.target)]
    }
}
fn body(game: &mut GameState, owner: PlayerId, power: i32) -> ObjectId {
    let definition = ironsmith_compiler_runtime::compile_to_runtime_definition(
        "Tap contributor",
        &format!("Type: Creature — Human\nPower/Toughness: {power}/{power}"),
        false,
    )
    .unwrap();
    game.create_object_from_definition(&definition, owner, Zone::Battlefield)
}
fn cast(game: &GameState, source: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(game, A)
        .unwrap()
        .into_iter()
        .find(|action| matches!(action,LegalAction::CastSpell{spell_id,..}if *spell_id==source))
}
