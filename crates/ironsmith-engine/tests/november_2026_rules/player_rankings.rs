use ironsmith::condition_eval::evaluate_condition_resolution;
use ironsmith::effect::Condition;
use ironsmith::{
    CardBuilder, CardId, CardType, EffectContext, GameState, PlayerFilter, PlayerId, Zone,
};

#[test]
fn ranking_players_ignores_unseen_leaders_and_preserves_ties() {
    let seats = [
        PlayerId(0),
        PlayerId(1),
        PlayerId(2),
        PlayerId(3),
        PlayerId(4),
    ];
    let [alice, bob, carol, dan, eve] = seats;
    let mut game = GameState::new(seats.map(|p| p.0.to_string()).to_vec(), 20);
    game.enable_limited_range_of_influence(seats.to_vec(), vec![1; 5])
        .unwrap();
    let land = CardBuilder::new(CardId::new(), "Land")
        .card_types(vec![CardType::Land])
        .build();
    for (id, life, cards) in [
        (alice, 18, 1),
        (bob, 25, 3),
        (carol, 30, 4),
        (dan, 5, 0),
        (eve, 12, 2),
    ] {
        game.write_life_total(id, life);
        for _ in 0..cards {
            game.create_object_from_card(&land, id, Zone::Hand);
        }
    }
    let matching = |game: &GameState, filter| {
        seats
            .into_iter()
            .filter(|id| {
                ironsmith::triggers::player_filter_matches_with_context(
                    &filter, *id, alice, game, None,
                )
            })
            .collect::<Vec<_>>()
    };
    let ranks = |game: &GameState| {
        [
            PlayerFilter::MostLifeTied,
            PlayerFilter::LowestLifeTied,
            PlayerFilter::MostCardsInHand,
        ]
        .map(|f| matching(game, f))
    };
    assert_eq!(ranks(&game), [vec![bob], vec![eve], vec![bob]]);
    game.write_life_total(eve, 25);
    game.create_object_from_card(&land, eve, Zone::Hand);
    assert_eq!(ranks(&game), [vec![bob, eve], vec![alice], vec![]]);
}

#[test]
fn life_and_hand_comparisons_use_the_ability_controllers_range() {
    let seats = [PlayerId(0), PlayerId(1), PlayerId(2), PlayerId(3)];
    let [alice, bob, carol, dan] = seats;
    let mut game = GameState::new(seats.map(|p| p.0.to_string()).to_vec(), 20);
    game.enable_limited_range_of_influence(seats.to_vec(), vec![1; 4])
        .unwrap();
    let land = CardBuilder::new(CardId::new(), "Land")
        .card_types(vec![CardType::Land])
        .build();
    let plane = CardBuilder::new(CardId::new(), "Plane")
        .card_types(vec![CardType::Plane])
        .build();
    let source = game.create_object_from_card(&land, alice, Zone::Battlefield);
    let plane = game.create_object_from_card(&plane, alice, Zone::Command);
    for (id, life, cards) in [(alice, 20, 1), (bob, 25, 3), (carol, 30, 4), (dan, 20, 2)] {
        game.write_life_total(id, life);
        for _ in 0..cards {
            game.create_object_from_card(&land, id, Zone::Hand);
        }
    }
    let conditions = [
        Condition::PlayerHasMoreLifeThanEachOtherPlayer {
            player: PlayerFilter::Specific(bob),
        },
        Condition::PlayerHasNoOpponentWithMoreLifeThan {
            player: PlayerFilter::Specific(bob),
        },
        Condition::PlayerHasMoreCardsInHandThanEachOtherPlayer {
            player: PlayerFilter::Specific(bob),
        },
    ];
    for (source, expected) in [(source, true), (plane, false)] {
        let ctx = EffectContext::new_default(source, alice);
        assert_eq!(
            conditions
                .each_ref()
                .map(|condition| evaluate_condition_resolution(&game, condition, &ctx).unwrap()),
            [expected; 3]
        );
    }
}

#[test]
fn permanent_comparisons_respect_opponents_and_the_observers_range() {
    use ironsmith::target::ObjectFilter;
    let seats = [PlayerId(0), PlayerId(1), PlayerId(2), PlayerId(3)];
    let [alice, bob, carol, dan] = seats;
    let mut game = GameState::new(seats.map(|p| p.0.to_string()).to_vec(), 20);
    game.set_teams(vec![vec![alice, carol], vec![bob, dan]])
        .unwrap();
    let land = CardBuilder::new(CardId::new(), "Land")
        .card_types(vec![CardType::Land])
        .build();
    let source = game.create_object_from_card(&land, alice, Zone::Battlefield);
    for (seat, count) in [(bob, 3), (carol, 4), (dan, 2)] {
        for _ in 0..count {
            game.create_object_from_card(&land, seat, Zone::Battlefield);
        }
    }
    let ctx = EffectContext::new_default(source, alice);
    let compare = |game: &GameState| {
        let player = PlayerFilter::Specific(bob);
        [
            Condition::AnOpponentControlsMoreThanPlayer {
                player: player.clone(),
                filter: ObjectFilter::land(),
            },
            Condition::AnOpponentHasFewerThanPlayer {
                player: player.clone(),
                filter: ObjectFilter::land(),
            },
            Condition::PlayerControlsMoreThanEachOtherPlayer {
                player,
                filter: ObjectFilter::land(),
            },
        ]
        .map(|c| evaluate_condition_resolution(game, &c, &ctx).unwrap())
    };
    assert_eq!(compare(&game), [false, true, false]);
    game.enable_limited_range_of_influence(seats.to_vec(), vec![1; 4])
        .unwrap();
    assert_eq!(compare(&game), [false, true, true]);
    game.create_object_from_card(&land, dan, Zone::Battlefield);
    assert_eq!(compare(&game), [false, false, false]);
}

#[test]
fn attack_conditions_only_observe_poisoned_defenders_and_unattacked_opponents_in_range() {
    use ironsmith::combat_state::{AttackTarget, AttackerInfo};
    use ironsmith::condition_eval::{ExternalEvaluationContext, evaluate_condition_external};
    use ironsmith::events::combat::{DeclaredAttackParticipant, PlayerAttackDeclarationEvent};
    use ironsmith::triggers::{AttackEventTarget, TriggerEvent};
    use ironsmith_core::CombatParticipantCondition as Combat;
    let seats = [PlayerId(0), PlayerId(1), PlayerId(2), PlayerId(3)];
    let [alice, bob, carol, dan] = seats;
    let mut game = GameState::new(seats.map(|p| p.0.to_string()).to_vec(), 20);
    game.enable_limited_range_of_influence(seats.to_vec(), vec![1; 4])
        .unwrap();
    let creature = CardBuilder::new(CardId::new(), "Creature")
        .card_types(vec![CardType::Creature])
        .build();
    let plane = CardBuilder::new(CardId::new(), "Plane")
        .card_types(vec![CardType::Plane])
        .build();
    let ordinary = game.create_object_from_card(&creature, alice, Zone::Battlefield);
    let plane = game.create_object_from_card(&plane, alice, Zone::Command);
    let mut attacks = vec![];
    for player in [alice, carol] {
        let attacker = game.create_object_from_card(&creature, bob, Zone::Battlefield);
        game.combat
            .get_or_insert_with(Default::default)
            .attackers
            .push(AttackerInfo {
                creature: attacker,
                target: AttackTarget::Player(player),
            });
        attacks.push(DeclaredAttackParticipant {
            creature: attacker,
            controller: bob,
            defending_player: player,
            target: AttackEventTarget::Player(player),
        });
    }
    // Bob and Dan are teammates. Carol is Bob's only opponent besides Alice.
    game.set_teams(vec![vec![alice, carol], vec![bob, dan]])
        .unwrap();
    game.player_mut(carol).unwrap().poison_counters = 1;
    let check = |game: &GameState, source, declaration: &[DeclaredAttackParticipant], condition| {
        let event = TriggerEvent::new_with_provenance(
            PlayerAttackDeclarationEvent {
                attacker: bob,
                defender: alice,
                turn_number: 1,
                combat_phase: 1,
                directly_attacked_player: true,
                declaration: Some(declaration.to_vec().into()),
            },
            Default::default(),
        );
        evaluate_condition_external(
            game,
            &Condition::CombatParticipant(condition),
            &ExternalEvaluationContext {
                source,
                controller: alice,
                triggering_event: Some(&event),
                ..Default::default()
            },
        )
    };
    for (source, expected) in [(ordinary, false), (plane, true)] {
        assert_eq!(
            check(&game, source, &attacks, Combat::AnyAttackedPlayerIsPoisoned),
            expected
        );
        // Both opposing players are currently being attacked directly.
        assert!(!check(
            &game,
            source,
            &attacks,
            Combat::AttackingPlayerHasUnattackedOtherOpponent
        ));
    }
    let walker = CardBuilder::new(CardId::new(), "Planeswalker")
        .card_types(vec![CardType::Planeswalker])
        .build();
    let walker = game.create_object_from_card(&walker, carol, Zone::Battlefield);
    // Attacking Carol's permanent leaves Carol herself unattacked.
    game.combat.as_mut().unwrap().attackers[1].target = AttackTarget::Planeswalker(walker);
    attacks[1].target = AttackEventTarget::Planeswalker(walker);
    for (source, expected) in [(ordinary, false), (plane, true)] {
        assert_eq!(
            check(
                &game,
                source,
                &attacks,
                Combat::AttackingPlayerHasUnattackedOtherOpponent
            ),
            expected
        );
    }
    // A new attacker (such as a myriad token) reaches Carol after declaration.
    let late = game.create_object_from_card(&creature, bob, Zone::Battlefield);
    game.combat.as_mut().unwrap().attackers.push(AttackerInfo {
        creature: late,
        target: AttackTarget::Player(carol),
    });
    assert!(!check(
        &game,
        plane,
        &attacks,
        Combat::AttackingPlayerHasUnattackedOtherOpponent
    ));
    game.player_mut(alice).unwrap().poison_counters = 1;
    assert!(check(
        &game,
        ordinary,
        &attacks,
        Combat::AnyAttackedPlayerIsPoisoned
    ));
}

#[test]
fn compiled_life_comparisons_distinguish_opponents_teammates_and_ties() {
    use ironsmith::AbilityKind;
    let clauses = [
        "you have more life than each opponent",
        "you have more life than each other player",
        "no opponent has more life than you",
        "you have the most life or are tied for most life",
    ];
    let conditions = clauses.map(|clause| {
        let text = format!("Type: Creature — Human\nPower/Toughness: 2/2\nWhenever this creature attacks, if {clause}, draw a card.");
        let definition = ironsmith_compiler_runtime::compile_to_runtime_definition("Life comparison", &text, false).unwrap();
        definition.abilities.iter().find_map(|ability| match &ability.kind {
            AbilityKind::Triggered(trigger) => trigger.intervening_if.clone(),
            _ => None,
        }).expect("authored intervening-if condition")
    });
    let seats = [PlayerId(0), PlayerId(1), PlayerId(2), PlayerId(3)];
    let [alice, bob, carol, dan] = seats;
    let mut game = GameState::new(seats.map(|p| p.0.to_string()).to_vec(), 20);
    game.set_teams(vec![vec![alice, carol], vec![bob, dan]])
        .unwrap();
    let source = game.new_object_id();
    let ctx = EffectContext::new_default(source, alice);
    let check = |game: &GameState| {
        conditions
            .each_ref()
            .map(|condition| evaluate_condition_resolution(game, condition, &ctx).unwrap())
    };
    game.write_life_total(alice, 25);
    game.write_life_total(carol, 30);
    assert_eq!(check(&game), [true, false, true, false]);
    game.write_life_total(bob, 25);
    game.write_life_total(carol, 25);
    assert_eq!(check(&game), [false, false, true, true]);

    game.set_teams(vec![vec![alice, bob, dan], vec![carol]])
        .unwrap();
    game.enable_limited_range_of_influence(seats.to_vec(), vec![1; 4])
        .unwrap();
    game.write_life_total(bob, 30);
    assert_eq!(check(&game), [true, false, true, false]);
}

#[test]
fn blocker_legality_checks_creature_leaders_from_the_attackers_seat() {
    use ironsmith::combat_state::{AttackTarget, AttackerInfo};

    let seats = [PlayerId(0), PlayerId(1), PlayerId(2), PlayerId(3)];
    let [alice, bob, carol, dan] = seats;
    let mut game = GameState::new(seats.map(|seat| seat.0.to_string()).to_vec(), 20);
    let horror = ironsmith_compiler_runtime::compile_to_runtime_definition(
        "Hooded Horror",
        "Type: Creature — Horror\nPower/Toughness: 4/4\nThis creature can't be blocked as long as defending player controls the most creatures or is tied for the most.",
        false,
    ).unwrap();
    let creature = CardBuilder::new(CardId::new(), "Creature")
        .card_types(vec![CardType::Creature])
        .build();
    let attacker = game.create_object_from_definition(&horror, alice, Zone::Battlefield);
    let blocker = game.create_object_from_card(&creature, bob, Zone::Battlefield);
    for seat in [bob, carol, carol, carol, dan, dan] {
        game.create_object_from_card(&creature, seat, Zone::Battlefield);
    }
    game.combat
        .get_or_insert_with(Default::default)
        .attackers
        .push(AttackerInfo {
            creature: attacker,
            target: AttackTarget::Player(bob),
        });
    let can_block = |game: &GameState| {
        ironsmith::rules::can_block(
            game.object(attacker).unwrap(),
            game.object(blocker).unwrap(),
            game,
        )
    };
    assert!(can_block(&game));
    game.enable_limited_range_of_influence(seats.to_vec(), vec![1; 4])
        .unwrap();
    assert!(!can_block(&game));
    game.create_object_from_card(&creature, dan, Zone::Battlefield);
    assert!(can_block(&game));
}
