//! cf8 p05: "repeat this process" forms that name what changes or who acts,
//! next to the condition-driven RepeatProcessEffect loop.
//! "Then repeat this process for instant cards with mana values 2 and 1"
//! performs the previous instruction again once per listed value, in order,
//! with that value in place of the one it named (CR 608.2c). "Repeat the
//! following process for each opponent in turn order" performs the rest of
//! the ability once per opponent, with "that player" bound to that opponent.
//! Source-authored; deliberately unrun.
#[path = "cf8_p05_support/mod.rs"]
mod support;

use ironsmith::effects::ChooseObjectsEffect;
use ironsmith::Zone;

const CLUSTER: &str = "repeat_process_variants";

#[test]
fn every_cluster_card_compiles_strictly_on_both_routes() {
    let rows = support::rows(CLUSTER);
    assert_eq!(rows.len(), 3);
    for row in &rows {
        support::definitions(row);
    }
}

#[test]
fn firemind_searches_for_mana_values_three_then_two_then_one() {
    for definition in support::definitions(&support::row(CLUSTER, "Firemind's Foresight")) {
        let searches = support::effects_of::<ChooseObjectsEffect>(&definition)
            .into_iter()
            .filter(|choice| choice.is_search && choice.zone == Some(Zone::Library))
            .collect::<Vec<_>>();
        assert_eq!(searches.len(), 3, "one search per mana value: {searches:#?}");
        // Each repetition keeps the instant restriction with its own value.
        let values = searches
            .iter()
            .map(|search| format!("{:?}", search.filter.mana_value))
            .collect::<Vec<_>>();
        assert_eq!(values.len(), 3);
        assert!(values[0].contains('3') && values[1].contains('2') && values[2].contains('1'), "{values:?}");
        assert_eq!(
            support::effects_of::<ironsmith::effects::ShuffleLibraryEffect>(&definition).len(),
            1
        );
    }
}

#[test]
fn protection_racket_runs_the_following_process_once_per_opponent() {
    for definition in support::definitions(&support::row(CLUSTER, "Protection Racket")) {
        let debug = support::debug(&definition);
        assert!(debug.contains("Opponent"), "{debug}");
        // The opponent of the current iteration decides whether to pay.
        assert!(debug.contains("IteratedPlayer"), "{debug}");
        assert!(debug.contains("PayLife") || debug.contains("LoseLife"), "{debug}");
    }
}

#[test]
fn timesifter_repeats_the_round_among_tied_players_then_the_winner_takes_a_turn() {
    for definition in support::definitions(&support::row(CLUSTER, "Timesifter")) {
        assert_eq!(
            support::effects_of::<ironsmith::effects::TagPlayersEffect>(&definition).len(),
            1,
            "every player starts as a contender"
        );
        assert_eq!(
            support::effects_of::<ironsmith::effects::KeepGreatestManaValuePlayersEffect>(&definition)
                .len(),
            1
        );
        let debug = support::debug(&definition);
        assert!(debug.contains("RepeatProcessEffect"), "{debug}");
        assert!(debug.contains("GreaterThan(1)"), "repeat while a tie remains: {debug}");
        assert!(debug.contains("ExtraTurn"), "{debug}");
    }
}

#[test]
fn guarded_optional_repeat_consumes_a_fresh_card_each_time() {
    use ironsmith::{
        GameState, PlayerId, StackEntry, decision::DecisionMaker,
        decisions::context::BooleanContext, game_loop::resolve_stack_entry_with,
    };
    use ironsmith_compiler_runtime::compile_to_runtime_definition;

    struct Offer {
        remaining: usize,
        seen: usize,
    }

    impl DecisionMaker for Offer {
        fn decide_boolean(&mut self, _: &GameState, ctx: &BooleanContext) -> bool {
            assert!(ctx.can_accept);
            self.seen += 1;
            assert!(self.seen <= 2, "reused an earlier card or stale gate");
            self.seen <= self.remaining
        }
    }

    let row = serde_json::json!({
        "name": "Guarded process",
        "type_line": "Sorcery",
        "mana_cost": "{8}{G}{G}",
        "oracle_text": "Exile the top card of your library. If it's a permanent card, you may put it onto the battlefield. If you do, repeat this process."
    });
    let land = compile_to_runtime_definition("Test land", "Type: Land", false).unwrap();
    let player = PlayerId::from_index(0);
    for spell in support::definitions(&row) {
        for (permanents, allowed, has_stop) in
            [(0, 2, true), (1, 2, false), (2, 2, true), (2, 1, true)]
        {
            let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
            let id = game.create_object_from_definition(&spell, player, Zone::Stack);
            if has_stop {
                game.create_object_from_definition(&spell, player, Zone::Library);
            }
            for _ in 0..permanents {
                game.create_object_from_definition(&land, player, Zone::Library);
            }
            game.push_to_stack(StackEntry::new(id, player));
            let mut dm = Offer {
                remaining: allowed,
                seen: 0,
            };
            resolve_stack_entry_with(&mut game, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(dm.seen, permanents);
            assert_eq!(game.battlefield.len(), allowed.min(permanents));
            assert_eq!(
                game.exile.len(),
                usize::from(has_stop || allowed < permanents)
            );
            assert_eq!(
                game.player(player).unwrap().library.len(),
                usize::from(allowed < permanents)
            );
        }
    }
}
