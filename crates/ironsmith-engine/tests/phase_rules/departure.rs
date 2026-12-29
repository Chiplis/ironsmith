use ironsmith::{
    GameState, PlayerId,
    game_state::{PlayerControlDuration, PlayerControlStart},
};
#[test]
fn phase_rules_shared_turn_control_survives_controlled_teammate_departure() {
    let [a, b, c, d] = [0, 1, 2, 3].map(PlayerId::from_index);
    for departing in [c, b] {
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
        g.set_teams(vec![vec![a], vec![b, c, d]]).unwrap();
        g.enable_shared_team_turns().unwrap();
        g.add_player_control(
            a,
            b,
            PlayerControlStart::NextTurn,
            PlayerControlDuration::WholeTurn,
            None,
        );
        g.turn.active_player = b;
        g.activate_pending_player_control(b);
        assert_eq!(g.controlling_player_for(d), a);
        assert!(g.leave_game(departing).unwrap());
        assert_eq!(g.controlling_player_for(d), a);
        assert!(g.leave_game(a).unwrap());
        assert_eq!(g.controlling_player_for(d), d);
    }
}

#[test]
fn phase_rules_departed_copier_cannot_create_a_stack_object() {
    use ironsmith::{
        Effect, StackEntry, Zone,
        effects::stack::CopySpellEffect,
        target::{ChooseSpec, PlayerFilter},
    };
    struct RetargetCheck(bool);
    impl ironsmith::DecisionMaker for RetargetCheck {
        fn decide_boolean(
            &mut self,
            _: &GameState,
            _: &ironsmith::decisions::context::BooleanContext,
        ) -> bool {
            self.0 = true;
            false
        }
    }
    for departed in [false, true] {
        let [a, b] = [0, 1].map(PlayerId::from_index);
        let mut game = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        let instant = ironsmith_compiler_runtime::compile_to_runtime_definition(
            "Probe",
            "Type: Instant\nThis spell deals 3 damage to any target.",
            false,
        )
        .unwrap();
        let id = game.create_object_from_definition(&instant, a, Zone::Stack);
        let mut entry = StackEntry::new(id, a);
        entry.targets = vec![ironsmith::Target::Player(a)];
        let requirements =
            ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &game,
                instant.spell_effect.as_ref().unwrap(),
                a,
                Some(id),
                None,
            );
        entry.target_assignments =
            ironsmith::game_loop::build_target_assignments(&requirements, &entry.targets, 0)
                .unwrap();
        game.push_to_stack(entry);
        let mut copy = CopySpellEffect::single(ChooseSpec::SpecificObject(id));
        copy.copier = PlayerFilter::Specific(b);
        let source = game.create_object_from_definition(&instant, a, Zone::Graveyard);
        game.push_to_stack(StackEntry::ability(
            source,
            a,
            vec![
                Effect::with_id(0, Effect::new(copy)),
                Effect::new(ironsmith::effects::stack::ChooseNewTargetsEffect::new(
                    ironsmith::effect::EffectId(0),
                    true,
                )),
            ],
        ));
        if departed {
            assert!(game.leave_game(b).unwrap());
        }
        let mut dm = RetargetCheck(false);
        ironsmith::game_loop::resolve_stack_entry_with(&mut game, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(dm.0, !departed, "departed: {departed}");
        assert_eq!(
            game.stack.len(),
            if departed { 1 } else { 2 },
            "departed: {departed}"
        );
    }
}
