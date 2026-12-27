pub(super) use ironsmith::cards::builders::CardDefinitionBuilder;
pub(super) use ironsmith::{
    CardDefinition, CardId, CardType, CounterType, GameState, ObjectId, Phase, PlayerId,
    PowerToughness, Zone,
};
use std::{collections::HashMap, sync::OnceLock};

pub(super) const A: PlayerId = PlayerId(0);
pub(super) const B: PlayerId = PlayerId(1);

pub(super) fn game() -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}

pub(super) fn creature(g: &mut GameState, name: &str, p: i32, t: i32) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(p, t))
        .build();
    g.create_object_from_definition(&d, A, Zone::Battlefield)
}

pub(super) fn card(id: usize) -> CardDefinition {
    static CASES: OnceLock<HashMap<usize, serde_json::Value>> = OnceLock::new();
    let cases = CASES.get_or_init(|| {
        super::FIXTURES
            .lines()
            .map(|line| {
                let row: serde_json::Value = serde_json::from_str(line).unwrap();
                (row["id"].as_u64().unwrap() as usize, row)
            })
            .collect()
    });
    let row = &cases[&id];
    let name = row["name"].as_str().unwrap();
    let block = row["block"].as_str().unwrap();
    ironsmith_compiler_runtime::compile_to_runtime_definition(name, block, false)
        .unwrap_or_else(|e| panic!("compilation failed for r{id} {name}: {e:?}"))
}
