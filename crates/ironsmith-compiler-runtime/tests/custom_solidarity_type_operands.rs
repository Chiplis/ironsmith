//! Actual source operands retain prior-choice identity and dynamic library legality.
#[path = "custom_final_next_wave_support.rs"]
mod source;
use ironsmith::{CardDefinition, GameState, ObjectId, PlayerId, Zone};
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
fn definitions(name: &str) -> [CardDefinition; 2] {
    let data: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/custom_mechanics/revolution-solidarity-complete.json"
    ))
    .unwrap();
    let card = data["mechanics"][0]["representative_cards"]
        .as_array()
        .unwrap()
        .iter()
        .find(|card| card["name"] == name)
        .unwrap();
    source::definitions(card).unwrap()
}
fn creature(game: &mut GameState, owner: PlayerId, zone: Zone, types: &str) -> ObjectId {
    let definition = ironsmith_compiler_runtime::compile_to_runtime_definition(
        "Type witness",
        &format!("Mana cost: {{0}}\nType: Creature — {types}\nPower/Toughness: 1/1"),
        false,
    )
    .unwrap();
    game.create_object_from_definition(&definition, owner, zone)
}
fn can_cast(game: &GameState, id: ObjectId) -> bool {
    ironsmith::decision::compute_legal_actions(game,A).unwrap().iter().any(|action|matches!(action,ironsmith::decision::LegalAction::CastSpell{spell_id,..}if *spell_id==id))
}
struct TypeChoices(usize);
impl ironsmith::decision::DecisionMaker for TypeChoices {
    fn decide_options(
        &mut self,
        _: &GameState,
        context: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        let name = if self.0 == 0 { "Zombie" } else { "Elf" };
        self.0 += 1;
        vec![
            context
                .options
                .iter()
                .find(|option| option.description.eq_ignore_ascii_case(name))
                .unwrap()
                .index,
        ]
    }
}
