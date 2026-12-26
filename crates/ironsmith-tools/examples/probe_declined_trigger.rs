//! Resolve the triggered body with optional payments declined and report any leftover delays.
use ironsmith::decision::DecisionMaker;
use ironsmith::decisions::context::BooleanContext;
use ironsmith::game_loop::resolve_stack_entry_with;
use ironsmith::game_state::StackEntry;
use ironsmith::{AbilityKind, GameState, PlayerId, Zone};
#[derive(Default)]
struct Decline(usize);
impl DecisionMaker for Decline {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.0 += 1;
        false
    }
}
fn main() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
}
fn run() {
    let names: Vec<String> = std::env::args().skip(1).collect();
    let cards = ironsmith_tools::load_card_payloads_by_names("cards.json", &names).unwrap();
    for payload in cards.values().flatten() {
        let def = ironsmith_tools::compile_runtime_definition_from_payload(payload).unwrap();
        for (i, ability) in def.abilities.iter().enumerate() {
            let AbilityKind::Triggered(t) = &ability.kind else {
                continue;
            };
            let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
            let alice = PlayerId(0);
            let source = game.create_object_from_definition(&def, alice, Zone::Battlefield);
            game.turn.active_player = alice;
            for mana in [
                ironsmith::mana::ManaSymbol::Red,
                ironsmith::mana::ManaSymbol::Black,
            ] {
                game.player_mut(alice).unwrap().mana_pool.add(mana, 5);
            }
            game.push_to_stack(StackEntry::ability(source, alice, t.effects.clone()));
            let mut dm = Decline::default();
            let result = resolve_stack_entry_with(&mut game, &mut dm);
            let event = ironsmith::triggers::TriggerEvent::new_with_provenance(
                ironsmith::events::BeginningOfEndStepEvent::new(alice),
                Default::default(),
            );
            let mut queue = ironsmith::triggers::TriggerQueue::new();
            let scheduled = game.effect_store.delayed_triggers.len();
            for entry in ironsmith::triggers::check_delayed_triggers(&mut game, &event) {
                queue.add(entry);
            }
            ironsmith::game_loop::put_triggers_on_stack(&mut game, &mut queue).unwrap();
            println!(
                "{} {}: {result:?}, {} declined, {scheduled} delayed, {} at end step",
                payload.name,
                i,
                dm.0,
                game.stack.len()
            );
            if !game.stack.is_empty() {
                println!(
                    "end step resolution {:?}",
                    resolve_stack_entry_with(&mut game, &mut dm)
                );
            }
        }
    }
}
