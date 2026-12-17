//! A sliced priority menu proves a card's normal cast even when one of its
//! alternative prices is a negative proof too large for any single slice.
//!
//! Nyxborn Hydra beside an Eldrazi Spawn and Eldrazi Repurposer: bestow
//! {X}{G}{G} cannot be paid, but the Spawn's sacrifice ability keeps the
//! quick bound from ruling it out, so its search outlasts a slice. Alternatives
//! are evaluated first; once a slice has suspended, the normal {X}{G} cast
//! must be checked first instead of waiting behind that search forever.

use ironsmith::alternative_cast::CastingMethod;
use ironsmith::decision::{LegalAction, ManaAnalysisSession, compute_actions_for_source};
use ironsmith::{CardDefinition, CardId, GameState, ObjectId, PlayerId, Zone};

const ALICE: PlayerId = PlayerId(0);
/// The wasm priority job's per-candidate work cap.
const CANDIDATE_WORK_CAP: usize = 128;

fn compile(name: &str, text: &str) -> CardDefinition {
    ironsmith_registry::compile_builder_to_runtime_definition(
        ironsmith_compiler::CardDefinitionBuilder::new(CardId::new(), name),
        text.to_owned(),
        false,
    )
    .unwrap_or_else(|error| panic!("{name}: {error:?}"))
}

const FOREST: &str = "Type: Basic Land — Forest\n({T}: Add {G}.)";
const MOUNTAIN: &str = "Type: Basic Land — Mountain\n({T}: Add {R}.)";
const ARBOR: &str = "Mana cost: {G}\nType: Creature — Elf Druid\nPower/Toughness: 1/1\n{T}: Untap target Forest.";
const REPURPOSER: &str = "Mana cost: {3}{G}\nType: Creature — Eldrazi Drone\nPower/Toughness: 3/3\nDevoid\nWhen you cast this spell or this creature dies, create a 0/1 colorless Eldrazi Spawn creature token with \"Sacrifice this token: Add {C}.\"";
const SPAWN: &str = "Type: Creature — Eldrazi Spawn\nPower/Toughness: 0/1\nSacrifice this token: Add {C}.";
const HYDRA: &str = "Mana cost: {X}{G}\nType: Enchantment Creature — Hydra\nPower/Toughness: 0/0\nBestow {X}{G}{G}\nReach, trample\nThis creature enters with X +1/+1 counters on it.\nEnchanted creature gets +1/+1 for each +1/+1 counter on this Aura and has reach and trample.";

fn board() -> (GameState, ObjectId) {
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    game.turn.phase = ironsmith::game_state::Phase::FirstMain;
    game.turn.step = None;
    game.turn.active_player = ALICE;
    game.turn.priority_player = Some(ALICE);
    let mut put = |name: &str, text: &str, tapped: bool, token: bool| {
        let id = game.create_object_from_definition(&compile(name, text), ALICE, Zone::Battlefield);
        if token { game.object_mut(id).unwrap().kind = ironsmith::object::ObjectKind::Token; }
        if tapped { game.tap(id); }
    };
    put("Forest", FOREST, false, false);
    put("Mountain", MOUNTAIN, false, false);
    put("Mountain", MOUNTAIN, true, false);
    put("Arbor Elf", ARBOR, true, false);
    put("Arbor Elf", ARBOR, false, false);
    put("Eldrazi Repurposer", REPURPOSER, false, false);
    put("Eldrazi Spawn", SPAWN, false, true);
    let hydra = game.create_object_from_definition(&compile("Nyxborn Hydra", HYDRA), ALICE, Zone::Hand);
    game.refresh_continuous_state().unwrap();
    (game, hydra)
}

#[test]
fn normal_cast_is_proven_while_an_unpayable_bestow_search_outlasts_its_slices() {
    let (game, hydra) = board();
    let is_normal = |action: &LegalAction| matches!(action, LegalAction::CastSpell { spell_id, casting_method: CastingMethod::Normal, .. } if *spell_id == hydra);
    assert!(compute_actions_for_source(&game, ALICE, Some(hydra)).unwrap().iter().any(is_normal));
    for budget in [8, 16, 32, 48] {
        let mut session = ManaAnalysisSession::menu_bound();
        let mut units = 0;
        let found = loop {
            let (actions, complete) = session.run_for_game(&game, budget, || compute_actions_for_source(&game, ALICE, Some(hydra)));
            units += session.last_slice_nodes().max(1);
            if actions.unwrap().iter().any(is_normal) { break true; }
            if complete || units >= CANDIDATE_WORK_CAP { break false; }
        };
        assert!(found, "budget {budget}: the normal cast was never proven within {units} units");
    }
}
