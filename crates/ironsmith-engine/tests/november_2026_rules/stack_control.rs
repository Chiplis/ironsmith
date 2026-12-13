use super::{A, card, put};
use ironsmith::game_loop::resolve_stack_entry;
use ironsmith::{GameState, ObjectId, PlayerId, StackEntry, Target, Zone};

const CASTER: PlayerId = PlayerId(1);
const TAKER: PlayerId = PlayerId(2);

fn spell_with_new_controller(game: &mut GameState, control: &str, original: &str) -> ObjectId {
    let original = put(game, original, A, Zone::Stack);
    game.push_to_stack(StackEntry::new(original, CASTER));
    let changing = game.create_object_from_definition(&card(control), TAKER, Zone::Stack);
    let mut entry = StackEntry::new(changing, TAKER);
    entry.targets.push(Target::Object(original));
    if control == "sudden-substitution" {
        let creature = put(game, "grizzly-bears", TAKER, Zone::Battlefield);
        entry.targets.push(Target::Object(creature));
    }
    let requirements = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        game,
        game.object(changing)
            .unwrap()
            .spell_effect
            .as_deref()
            .unwrap(),
        TAKER,
        Some(changing),
        None,
    );
    assert_eq!(requirements.len(), entry.targets.len(), "{control}");
    for (index, requirement) in requirements.into_iter().enumerate() {
        entry
            .target_assignments
            .push(ironsmith::game_state::TargetAssignment {
                spec: requirement.spec,
                range: index..index + 1,
            });
    }
    game.push_to_stack(entry);
    resolve_stack_entry(game).unwrap();
    assert_eq!(game.current_controller(original), Some(TAKER), "{control}");
    original
}

#[test]
fn original_caster_departure_keeps_a_foreign_spell_under_its_current_controller() {
    for control in ["aethersnatch", "commandeer", "sudden-substitution"] {
        for leaving in [CASTER, TAKER, A] {
            let mut game = GameState::new((0..4).map(|i| format!("Seat {i}")).collect(), 20);
            let spell = spell_with_new_controller(&mut game, control, "divination");
            let stable = game.object(spell).unwrap().stable_id;
            let reader = if leaving == TAKER { CASTER } else { TAKER };
            for _ in 0..2 {
                put(&mut game, "forest", reader, Zone::Library);
            }
            game.concede_game(leaving).unwrap();
            if leaving == A {
                assert!(game.stack.is_empty(), "{control}");
                assert!(game.find_object_by_stable_id(stable).is_none());
                continue;
            }
            assert!(
                game.stack.iter().any(|entry| entry.object_id == spell),
                "{control}, seat {leaving:?}"
            );
            assert_eq!(game.current_controller(spell), Some(reader));
            resolve_stack_entry(&mut game).unwrap();
            assert_eq!(game.player(reader).unwrap().hand.len(), 2);
            let card = game.find_object_by_stable_id(stable).unwrap();
            assert_eq!(game.object(card).unwrap().zone, Zone::Graveyard);
            assert_eq!(game.object(card).unwrap().owner, A);
        }
    }
}

#[test]
fn a_later_control_change_returning_a_spell_to_a_departed_caster_exiles_it_immediately() {
    let mut game = GameState::new((0..4).map(|i| format!("Seat {i}")).collect(), 20);
    let spell = spell_with_new_controller(&mut game, "aethersnatch", "sol-ring");
    let stable = game.object(spell).unwrap().stable_id;
    game.concede_game(CASTER).unwrap();
    assert_eq!(game.object(spell).unwrap().zone, Zone::Stack);
    game.concede_game(TAKER).unwrap();
    let card = game.find_object_by_stable_id(stable).unwrap();
    assert_eq!(game.object(card).unwrap().zone, Zone::Exile);
    assert!(game.stack.is_empty());
}

#[test]
fn control_expiry_exiles_a_spell_as_soon_as_its_source_leaves() {
    use ironsmith::effects::GainControlEffect;
    use ironsmith::{ChooseSpec, Effect, Until};

    for seats in [4, 10] {
        let mut game = GameState::new((0..seats).map(|i| format!("Seat {i}")).collect(), 20);
        if seats == 10 {
            game.restore_grand_melee((0..seats).map(PlayerId).collect())
                .unwrap();
        }
        let spell = put(&mut game, "sol-ring", A, Zone::Stack);
        game.push_to_stack(StackEntry::new(spell, CASTER));
        let stable = game.object(spell).unwrap().stable_id;
        let source = put(&mut game, "grizzly-bears", TAKER, Zone::Battlefield);
        game.push_to_stack(StackEntry::ability(
            source,
            TAKER,
            vec![Effect::new(GainControlEffect::new(
                ChooseSpec::SpecificObject(spell),
                Until::ThisLeavesTheBattlefield,
            ))],
        ));
        resolve_stack_entry(&mut game).unwrap();
        game.concede_game(CASTER).unwrap();
        assert_eq!(game.object(spell).unwrap().zone, Zone::Stack);
        assert_eq!(game.stack[0].controller, TAKER);
        if seats == 10 {
            game.select_grand_melee_turn_marker(2).unwrap();
        }
        let remover = PlayerId(3);
        let murder = put(&mut game, "murder", remover, Zone::Stack);
        game.push_to_stack(
            StackEntry::new(murder, remover).with_targets(vec![Target::Object(source)]),
        );
        resolve_stack_entry(&mut game).unwrap();
        if seats == 10 {
            game.select_grand_melee_turn_marker(1).unwrap();
        }
        assert!(game.stack.is_empty());
        let exiled = game.find_object_by_stable_id(stable).unwrap();
        assert_eq!(game.object(exiled).unwrap().zone, Zone::Exile);
    }
}

#[test]
fn a_grand_melee_stack_tracks_the_current_controller_after_switching_markers() {
    for leaving in [CASTER, TAKER, A] {
        let mut game = GameState::new((0..10).map(|i| format!("Seat {i}")).collect(), 20);
        game.restore_grand_melee((0..10).map(PlayerId).collect())
            .unwrap();
        let spell = spell_with_new_controller(&mut game, "aethersnatch", "sol-ring");
        // Seat 3 is in range of the taker, but outside the range of the caster and marker.
        assert!(
            game.grand_melee_priority_players_for(1)
                .contains(&PlayerId(3))
        );
        game.select_grand_melee_turn_marker(2).unwrap();
        assert!(game.stack.is_empty());
        assert!(
            game.grand_melee_priority_players_for(1)
                .contains(&PlayerId(3))
        );
        game.concede_game(leaving).unwrap();
        game.select_grand_melee_turn_marker(1).unwrap();
        if leaving == A {
            assert!(game.stack.is_empty());
            assert!(game.object(spell).is_none());
        } else {
            let controller = if leaving == CASTER { TAKER } else { CASTER };
            assert_eq!(game.stack.len(), 1);
            assert_eq!(game.stack[0].object_id, spell);
            assert_eq!(game.stack[0].controller, controller);
            let stable = game.object(spell).unwrap().stable_id;
            resolve_stack_entry(&mut game).unwrap();
            let permanent = game.find_object_by_stable_id(stable).unwrap();
            assert_eq!(game.object(permanent).unwrap().zone, Zone::Battlefield);
            assert_eq!(game.object(permanent).unwrap().initial_controller, CASTER);
            assert_eq!(game.current_controller(permanent), Some(controller));
        }
    }
}

#[test]
fn a_pending_ability_keeps_its_controller_when_the_source_spell_changes_control() {
    use ironsmith::Effect;
    let mut game = GameState::new((0..4).map(|i| format!("Seat {i}")).collect(), 20);
    let spell = put(&mut game, "sol-ring", A, Zone::Stack);
    game.push_to_stack(StackEntry::new(spell, CASTER));
    game.push_to_stack(StackEntry::ability(spell, CASTER, Vec::<Effect>::new()));
    let control = put(&mut game, "aethersnatch", TAKER, Zone::Stack);
    game.push_to_stack(StackEntry::new(control, TAKER).with_targets(vec![Target::Object(spell)]));
    resolve_stack_entry(&mut game).unwrap();
    assert_eq!(game.stack[0].controller, TAKER);
    assert_eq!(game.stack[1].controller, CASTER);
    game.concede_game(CASTER).unwrap();
    assert_eq!(game.stack.len(), 1);
    assert!(!game.stack[0].is_ability);
    assert_eq!(game.stack[0].object_id, spell);
}

#[test]
fn the_player_taking_a_duress_can_choose_its_caster_as_the_new_target() {
    use ironsmith::decisions::context::{BooleanContext, TargetsContext};
    use ironsmith::game_state::TargetAssignment;

    struct Retarget(bool);
    impl ironsmith::DecisionMaker for Retarget {
        fn decide_boolean(&mut self, _: &GameState, ctx: &BooleanContext) -> bool {
            assert_eq!(ctx.player, TAKER);
            true
        }
        fn decide_targets(&mut self, _: &GameState, ctx: &TargetsContext) -> Vec<Target> {
            assert_eq!(ctx.player, TAKER);
            let legal = &ctx.requirements[0].legal_targets;
            assert!(legal.contains(&Target::Player(CASTER)));
            assert!(!legal.contains(&Target::Player(TAKER)));
            self.0 = true;
            vec![Target::Player(CASTER)]
        }
    }
    for control in ["aethersnatch", "commandeer"] {
        let mut game = GameState::new((0..4).map(|i| format!("Seat {i}")).collect(), 20);
        let duress = put(&mut game, "duress", CASTER, Zone::Stack);
        let program = game
            .object(duress)
            .unwrap()
            .spell_effect
            .as_deref()
            .unwrap();
        let requirements =
            ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &game,
                program,
                CASTER,
                Some(duress),
                None,
            );
        game.push_to_stack(
            StackEntry::new(duress, CASTER)
                .with_targets(vec![Target::Player(PlayerId(3))])
                .with_target_assignments(vec![TargetAssignment {
                    spec: requirements[0].spec.clone(),
                    range: 0..1,
                }]),
        );
        let changing = put(&mut game, control, TAKER, Zone::Stack);
        game.push_to_stack(
            StackEntry::new(changing, TAKER).with_targets(vec![Target::Object(duress)]),
        );
        let mut choices = Retarget(false);
        ironsmith::game_loop::resolve_stack_entry_with(&mut game, &mut choices).unwrap().expect_complete();
        assert!(choices.0, "{control} should offer to retarget Duress");
        assert_eq!(game.stack[0].targets, [Target::Player(CASTER)]);
    }
}

#[test]
fn invert_polarity_publishes_control_only_for_a_won_flip() {
    use ironsmith::CoinFace;
    use ironsmith::decision::SelectFirstDecisionMaker;
    for face in [CoinFace::Heads, CoinFace::Tails] {
        let mut game = GameState::new((0..4).map(|i| format!("Seat {i}")).collect(), 20);
        let spell = put(&mut game, "divination", A, Zone::Stack);
        game.push_to_stack(StackEntry::new(spell, CASTER));
        let stable = game.object(spell).unwrap().stable_id;
        let steal = put(&mut game, "invert-polarity", TAKER, Zone::Stack);
        game.push_to_stack(StackEntry::new(steal, TAKER).with_targets(vec![Target::Object(spell)]));
        game.force_next_coin_flip(face);
        ironsmith::game_loop::resolve_stack_entry_with(&mut game, &mut SelectFirstDecisionMaker)
            .unwrap().expect_complete();
        if face == CoinFace::Heads {
            assert_eq!(game.stack.len(), 1);
            assert_eq!(game.stack[0].controller, TAKER);
            game.concede_game(CASTER).unwrap();
            assert_eq!(game.stack[0].object_id, spell);
        } else {
            assert!(game.stack.is_empty());
            let countered = game.find_object_by_stable_id(stable).unwrap();
            assert_eq!(game.object(countered).unwrap().zone, Zone::Graveyard);
        }
    }
}

#[test]
fn chefs_kiss_keeps_the_stolen_spell_and_its_copy_when_the_caster_leaves() {
    use ironsmith::game_state::TargetAssignment;
    let mut game = GameState::new((0..4).map(|i| format!("Seat {i}")).collect(), 20);
    let spell = put(&mut game, "tome-scour", A, Zone::Stack);
    let program = game.object(spell).unwrap().spell_effect.as_deref().unwrap();
    let requirements = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        &game,
        program,
        CASTER,
        Some(spell),
        None,
    );
    game.push_to_stack(
        StackEntry::new(spell, CASTER)
            .with_targets(vec![Target::Player(TAKER)])
            .with_target_assignments(vec![TargetAssignment {
                spec: requirements[0].spec.clone(),
                range: 0..1,
            }]),
    );
    let kiss = put(&mut game, "chefs-kiss", TAKER, Zone::Stack);
    game.push_to_stack(StackEntry::new(kiss, TAKER).with_targets(vec![Target::Object(spell)]));
    resolve_stack_entry(&mut game).unwrap();
    assert_eq!(game.stack.len(), 2);
    assert_eq!(game.object(game.stack[0].object_id).unwrap().owner, A);
    assert_eq!(game.object(game.stack[1].object_id).unwrap().owner, TAKER);
    for entry in &game.stack {
        assert_eq!(entry.controller, TAKER);
        assert!(matches!(entry.targets.as_slice(), [Target::Player(player)] if *player != TAKER));
    }
    game.concede_game(CASTER).unwrap();
    assert_eq!(game.stack.len(), 2);
    assert!(game.stack.iter().all(|entry| entry.controller == TAKER));
}
