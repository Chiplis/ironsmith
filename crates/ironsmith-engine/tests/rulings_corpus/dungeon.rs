//! Ordinary venture choices and initiative use the shipped dungeon definitions.
//! The engine represents command-zone dungeons with active_dungeon(player).
use super::*;
use ironsmith::{
    AttackTarget, AttackerDeclaration, DecisionMaker, Effect, PlayerFilter, StackEntry, Step,
    TriggerQueue, TurnAction, TurnRunner, TurnRunnerState, UnifiedObjectSnapshot,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::SelectOptionsContext,
    dungeon::register_dungeon_definition,
    game_loop::{
        apply_attacker_declarations, check_and_apply_sbas, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};

const MINE: &str = "Lost Mine of Phandelver";
const TOMB: &str = "Tomb of Annihilation";
const MAGE: &str = "Dungeon of the Mad Mage";
const UNDER: &str = "Undercity";
const FINAL: &str = "Temple of Dumathoin";

fn register() {
    static READY: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    READY.get_or_init(|| {
        for (name, route) in [
            (MINE, "lost-mine-of-phandelver"),
            (TOMB, "tomb-of-annihilation"),
            (MAGE, "dungeon-of-the-mad-mage"),
            (UNDER, "undercity"),
        ] {
            let d = super::subject(&serde_json::json!({"route":route,"faces":[name]}));
            register_dungeon_definition(&d[0]).unwrap();
        }
    });
}
struct Plan<'a>(&'a str);
impl DecisionMaker for Plan<'_> {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.options.iter().any(|o| o.description == MINE) {
            assert_eq!(c.player, A);
            for n in [MINE, TOMB, MAGE] {
                assert!(c.options.iter().any(|o| o.legal && o.description == n));
            }
            assert!(!c.options.iter().any(|o| o.legal && o.description == UNDER));
        }
        if let Some(p) = g.active_dungeon(A)
            && p.dungeon_name == MINE
            && ["Cave Entrance", "Mine Tunnels", "Goblin Lair"].contains(&p.room_name.as_str())
            && c.options.iter().any(|o| o.description == self.0)
        {
            let allowed = match p.room_name.as_str() {
                "Cave Entrance" => ["Goblin Lair", "Mine Tunnels"],
                "Mine Tunnels" => ["Dark Pool", "Fungi Cavern"],
                _ => ["Storeroom", "Dark Pool"],
            };
            assert_eq!(c.options.iter().filter(|o| o.legal).count(), 2);
            assert!(
                c.options
                    .iter()
                    .filter(|o| o.legal)
                    .all(|o| allowed.contains(&o.description.as_str()))
            );
        }
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.description == self.0)
        {
            vec![o.index]
        } else {
            First.decide_options(g, c)
        }
    }
}
fn resolve(g: &mut GameState, choice: &str) {
    resolve_stack_entry_with(g, &mut Plan(choice))
        .unwrap()
        .expect_complete();
}
fn queued(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack_one(g: &mut GameState, p: PlayerId) {
    let mut q = queued(g);
    assert_eq!(q.entries.len(), 1);
    assert_eq!(q.entries[0].controller, p);
    let before = g.stack.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), before + 1);
}
fn room(g: &GameState, p: PlayerId, dungeon: &str, room: &str) {
    let progress = g.active_dungeon(p).unwrap();
    assert_eq!(progress.dungeon_name, dungeon);
    assert_eq!(progress.room_name, room);
}
fn venture(
    g: &mut GameState,
    src: ObjectId,
    under: bool,
    choice: &str,
    dungeon: &str,
    destination: &str,
) {
    let before = g.stack.len();
    let action = if under {
        Effect::venture_into_undercity_player(PlayerFilter::You)
    } else {
        Effect::venture_into_dungeon_player(PlayerFilter::You)
    };
    g.push_to_stack(StackEntry::ability(src, A, vec![action]));
    resolve(g, choice);
    room(g, A, dungeon, destination);
    assert_eq!(g.stack.len(), before);
    let mut q = queued(g);
    assert_eq!(q.entries.len(), 1);
    assert_eq!(q.entries[0].source_name, destination);
    assert_eq!(q.entries[0].controller, A);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), before + 1);
}
fn walk(c: &Case, key: &str) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Hand);
    assert!(g.active_dungeon(A).is_none());
    if matches!(key, "outside" | "restricted" | "choice") {
        for (name, first) in [
            (MINE, "Cave Entrance"),
            (TOMB, "Trapped Entry"),
            (MAGE, "Yawning Portal"),
        ] {
            let mut trial = g.clone();
            venture(&mut trial, src, false, name, name, first);
            assert!(trial.players[0].library.is_empty());
            assert!(trial.active_dungeon(B).is_none());
        }
    }
    venture(&mut g, src, false, MINE, MINE, "Cave Entrance");
    if matches!(key, "forward" | "choice") {
        let mut alt = g.clone();
        venture(&mut alt, src, false, "Mine Tunnels", MINE, "Mine Tunnels");
        venture(&mut alt, src, false, "Dark Pool", MINE, "Dark Pool");
    }
    if key == "pending" {
        venture(&mut g, src, false, "Goblin Lair", MINE, "Goblin Lair");
        assert_eq!(g.stack.len(), 2);
        resolve(&mut g, "");
        resolve(&mut g, "");
    } else {
        resolve(&mut g, "");
        venture(
            &mut g,
            src,
            key == "continue",
            "Goblin Lair",
            MINE,
            "Goblin Lair",
        );
        resolve(&mut g, "");
    }
    assert_eq!(g.battlefield.len(), 1, "Goblin Lair resolves once");
    venture(&mut g, src, false, "Dark Pool", MINE, "Dark Pool");
    resolve(&mut g, "");
    assert_eq!((g.players[0].life, g.players[1].life), (21, 19));
    g.create_object_from_definition(&c.def, A, Zone::Library);
    venture(&mut g, src, false, "", MINE, FINAL);
    check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
    assert!(!g.has_completed_dungeon(A));
    room(&g, A, MINE, FINAL);
    if matches!(key, "pending" | "continue") {
        if key == "continue" {
            venture(&mut g, src, true, "", UNDER, "Secret Entrance");
        } else {
            venture(&mut g, src, false, TOMB, TOMB, "Trapped Entry");
        }
        assert_eq!(g.stack.len(), 2);
        assert!(g.has_completed_named_dungeon(A, MINE));
        resolve(&mut g, "");
        resolve(&mut g, "");
        assert_eq!(g.players[0].hand.len(), 2, "old final room still draws");
    } else {
        resolve(&mut g, "");
        assert_eq!(g.players[0].hand.len(), 2);
        check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
        assert!(g.active_dungeon(A).is_none());
        assert_eq!(g.completed_dungeons(A), &[MINE.to_string()]);
        venture(&mut g, src, false, MINE, MINE, "Cave Entrance");
        assert!(g.has_completed_named_dungeon(A, MINE));
    }
    assert!(!g.has_completed_dungeon(B));
}
fn take(g: &mut GameState, source: ObjectId, p: PlayerId) {
    let first = g.active_dungeon(p).is_none();
    g.push_to_stack(StackEntry::ability(
        source,
        p,
        vec![Effect::take_initiative_player(PlayerFilter::You)],
    ));
    resolve(g, "");
    assert_eq!(g.initiative(), Some(p));
    assert_eq!(g.active_dungeon(p).is_none(), first);
    stack_one(g, p);
    resolve(g, "Lost Well");
    room(
        g,
        p,
        UNDER,
        if first {
            "Secret Entrance"
        } else {
            "Lost Well"
        },
    );
    stack_one(g, p);
    resolve(g, "");
}
fn initiative(c: &Case, key: &str) {
    let mut g = game();
    let source = g.create_object_from_definition(&c.def, A, Zone::Hand);
    assert_eq!(g.initiative(), None);
    if key == "undercity" {
        venture(&mut g, source, true, MINE, UNDER, "Secret Entrance");
        assert_eq!(g.initiative(), None);
    } else {
        take(&mut g, source, A);
        if key == "retake" {
            take(&mut g, source, A);
        }
        take(&mut g, source, B);
        assert!(g.has_initiative(B) && !g.has_initiative(A));
        room(
            &g,
            A,
            UNDER,
            if key == "retake" {
                "Lost Well"
            } else {
                "Secret Entrance"
            },
        );
    }
}
fn departure() {
    for active in [A, B] {
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        g.turn.active_player = active;
        g.set_initiative(Some(B));
        assert!(g.leave_game(B).unwrap());
        assert_eq!(
            g.initiative(),
            Some(if active == A { A } else { PlayerId(2) })
        );
    }
}
fn inherent() {
    for p in [A, B] {
        let mut g = game();
        g.set_initiative(Some(p));
        let mut q = TriggerQueue::new();
        let mut runner = TurnRunner::from_state_for_sync(TurnRunnerState::Upkeep);
        assert!(matches!(
            runner.advance(&mut g, &mut q).unwrap(),
            TurnAction::RunPriority
        ));
        assert_eq!(q.entries.len(), usize::from(p == A));
        if p == A {
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            resolve(&mut g, "");
            room(&g, A, UNDER, "Secret Entrance");
        }
    }
    let mut g = game();
    g.set_initiative(Some(B));
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let d = CardDefinitionBuilder::new(CardId::new(), "Attacker")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(1, 2))
        .haste()
        .build();
    let attacks = [0, 1].map(|_| AttackerDeclaration {
        creature: g.create_object_from_definition(&d, A, Zone::Battlefield),
        target: AttackTarget::Player(B),
    });
    let mut combat = ironsmith::combat_state::new_combat();
    let mut q = TriggerQueue::new();
    apply_attacker_declarations(&mut g, &mut combat, &mut q, &attacks).unwrap();
    g.combat = Some(combat.clone());
    let mut runner = TurnRunner::from_state_for_sync(TurnRunnerState::CombatDamageRegular);
    *runner.combat_mut() = combat;
    for _ in 0..12 {
        match runner.advance(&mut g, &mut q).unwrap() {
            TurnAction::Continue => {}
            TurnAction::RunPriority => break,
            _ => panic!("unexpected combat decision"),
        }
    }
    assert_eq!(g.players[1].life, 18);
    assert_eq!(q.entries.len(), 1);
    assert_eq!(q.entries[0].controller, B);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    resolve(&mut g, "");
    assert_eq!(g.initiative(), Some(A));
    stack_one(&mut g, A);
    resolve(&mut g, "");
    room(&g, A, UNDER, "Secret Entrance");
}
fn enter(g: &mut GameState, c: &Case) -> ObjectId {
    let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let stable = g.object(spell).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(spell, A));
    resolve(g, "");
    g.find_object_by_stable_id(stable).unwrap()
}
fn named(c: &Case) {
    match c.scenario.as_str() {
        "venture_etb" | "initiative_etb" => {
            let mut g = game();
            enter(&mut g, c);
            assert_eq!(g.initiative(), None);
            assert!(g.active_dungeon(A).is_none());
            stack_one(&mut g, A);
            resolve(&mut g, MINE);
            if c.scenario == "initiative_etb" {
                assert_eq!(g.initiative(), Some(A));
                assert!(g.active_dungeon(A).is_none());
                stack_one(&mut g, A);
                resolve(&mut g, "");
                room(&g, A, UNDER, "Secret Entrance");
            } else {
                room(&g, A, MINE, "Cave Entrance");
            }
            stack_one(&mut g, A);
        }
        "acererak" | "acererak_removed" => {
            for state in ["before", "during", "removed", "normal"] {
                let mut g = game();
                if state == "before" {
                    g.record_completed_dungeon(A, TOMB);
                }
                let id = enter(&mut g, c);
                if state == "before" {
                    assert!(queued(&mut g).entries.is_empty());
                    assert!(g.battlefield.contains(&id));
                } else {
                    stack_one(&mut g, A);
                    if state == "during" {
                        g.record_completed_dungeon(A, TOMB);
                    }
                    if state == "removed" {
                        g.move_object_by_effect(id, Zone::Graveyard).unwrap();
                    }
                    resolve(&mut g, MINE);
                    assert_eq!(g.players[0].hand.len(), usize::from(state == "normal"));
                    assert_eq!(g.battlefield.contains(&id), state == "during");
                    if state == "during" {
                        assert!(g.active_dungeon(A).is_none());
                    } else {
                        room(&g, A, MINE, "Cave Entrance");
                    }
                }
            }
        }
        "nadaar" | "gargoyle" | "stalker" => {
            for completed in [A, B] {
                let mut g = game();
                g.record_completed_dungeon(completed, MINE);
                let other = creature(&mut g, "Witness", 2, 3);
                let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                let view = UnifiedObjectSnapshot::from_object_with_calculated_characteristics(
                    g.object(id).unwrap(),
                    &g,
                );
                match c.scenario.as_str() {
                    "stalker" => assert_eq!(view.has_double_strike(), completed == A),
                    "gargoyle" => {
                        assert_eq!(view.has_flying(), completed == A);
                        assert_eq!(
                            g.calculated_power(id),
                            Some(if completed == A { 3 } else { 0 })
                        );
                    }
                    _ => {
                        assert_eq!(
                            g.calculated_power(other),
                            Some(if completed == A { 3 } else { 2 })
                        );
                        assert_eq!(
                            g.calculated_toughness(other),
                            Some(if completed == A { 4 } else { 3 })
                        );
                    }
                }
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    register();
    match c.scenario.strip_prefix("shared:") {
        Some("departure") => departure(),
        Some("inherent") => inherent(),
        Some(key @ ("undercity" | "transfer" | "retake")) => initiative(c, key),
        Some(key) => walk(c, key),
        None => named(c),
    }
}
