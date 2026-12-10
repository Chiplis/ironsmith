//! CR 603.2. A triggered ability observes the player named by its condition.
use ironsmith::events::mana::ManaProductionProvenance;
use ironsmith::events::other::{
    CardRevealedEvent, GiftGivenEvent, KeywordActionEvent, KeywordActionKind, LandPlayedEvent,
    SearchLibraryEvent, ShuffleLibraryEvent,
};
use ironsmith::events::{EventCause, ManaAddedEvent, SacrificeEvent};
use ironsmith::triggers::*;
use ironsmith::{
    CardBuilder, CardId, CardType, GameState, ManaSymbol, ObjectFilter, PlayerFilter, PlayerId,
    Zone,
};

#[test]
fn a_chosen_player_condition_observes_only_that_players_actions() {
    let mut game = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    let [alice, bob, carol] = [PlayerId(0), PlayerId(1), PlayerId(2)];
    let land = CardBuilder::new(CardId::new(), "Test land")
        .card_types(vec![CardType::Land])
        .build();
    let source = game.create_object_from_card(&land, alice, Zone::Battlefield);
    game.set_chosen_player(source, bob);
    let mut mismatches = Vec::new();
    for actor in [alice, bob, carol] {
        let object = game.create_object_from_card(&land, actor, Zone::Battlefield);
        let snapshot = ironsmith::snapshot::ObjectSnapshot::from_object_id(&game, object).unwrap();
        use PlayerFilter::ChosenPlayer;
        let mana = ManaAddedEvent::new(object, actor, actor, vec![ManaSymbol::Green])
            .with_production_provenance(ManaProductionProvenance::TappedSourceForMana);
        let mut sacrifice = SacrificeEvent::new(object, None);
        sacrifice.sacrificing_player = Some(actor);
        let clash = KeywordActionEvent::new(KeywordActionKind::Clash, actor, source, 1)
            .with_player_tags([(ironsmith::tag::TagKey::from("winner"), vec![actor])].into());
        let played = LandPlayedEvent::with_current_snapshot(
            object,
            actor,
            Zone::Hand,
            Zone::Battlefield,
            &game,
        )
        .unwrap();
        let ctx = TriggerContext::for_source(source, alice, &game);
        macro_rules! check {
            ($matcher:expr, $event:expr) => {{
                let matcher = $matcher;
                let event = TriggerEvent::new_with_provenance($event, Default::default());
                if matcher.matches(&event, &ctx) != (actor == bob) {
                    mismatches.push((matcher.display(), actor));
                }
            }};
        }
        check!(
            PlayerPlaysLandTrigger::new(ChosenPlayer, ObjectFilter::land()),
            played
        );
        check!(
            PlayerSacrificesTrigger::new(ChosenPlayer, ObjectFilter::land()),
            sacrifice
        );
        check!(
            PlayerSearchesLibraryTrigger::new(ChosenPlayer),
            SearchLibraryEvent::new(actor, Some(actor))
        );
        check!(
            PlayerShufflesLibraryTrigger::new(ChosenPlayer, false, false),
            ShuffleLibraryEvent::new(actor, EventCause::from_game_rule())
        );
        check!(
            PlayerRevealsCardTrigger::new(ChosenPlayer, ObjectFilter::default(), false),
            CardRevealedEvent::new(actor, object, Zone::Hand, Some(source), Some(snapshot))
        );
        check!(
            PlayerGivesGiftTrigger::new(ChosenPlayer),
            GiftGivenEvent::new(actor, if actor == alice { bob } else { alice }, source)
        );
        check!(
            KeywordActionTrigger::new(KeywordActionKind::Manifest, ChosenPlayer),
            KeywordActionEvent::new(KeywordActionKind::Manifest, actor, source, 1)
        );
        check!(
            ExpendTrigger::new(ChosenPlayer, 4),
            KeywordActionEvent::new(KeywordActionKind::Expend, actor, source, 4)
        );
        check!(WinsClashTrigger::new(ChosenPlayer), clash);
        check!(
            TapForManaTrigger::new(ChosenPlayer, ObjectFilter::land()),
            mana.clone()
        );
        check!(
            ManaFromSourceTrigger {
                player: ChosenPlayer,
                filter: ObjectFilter::land()
            },
            mana.clone()
        );
        check!(ManaAddedTrigger::new(ChosenPlayer), mana);
        let die = ironsmith::events::other::DieRolledEvent::new(actor, source, 6, 6);
        check!(PlayerRollsDieTrigger::new(ChosenPlayer), die.clone());
        check!(
            PlayerRollsPlanarDieTrigger(ChosenPlayer),
            ironsmith::events::other::DieRolledEvent::new_planar(actor, source, 2)
        );
        check!(
            PlayerRollsHighestNaturalResultTrigger::new(ChosenPlayer),
            die.clone()
        );
        check!(PlayerRollsResultTrigger::new(ChosenPlayer, 6), die.clone());
        check!(
            QualifiedDieRollTrigger {
                player: ChosenPlayer,
                result: None,
                natural: true,
                ordinal: Some(1)
            },
            die.with_turn_ordinal(1)
        );
        check!(
            PlayerCoinFlipResultTrigger::new(ChosenPlayer, true),
            ironsmith::events::other::CoinFlippedEvent {
                player: actor,
                source,
                winner: Some(actor),
                loser: None,
                face: ironsmith::CoinFace::Heads,
                call: Some(ironsmith::CoinFace::Heads),
                turn_ordinal: 1,
                instruction_ordinal: 1,
            }
        );
        check!(
            PlayerLosesGameTrigger::new(ChosenPlayer),
            ironsmith::events::other::PlayerLosesGameEvent::new(actor)
        );
        check!(
            BeginningOfCleanupStepTrigger::new(ChosenPlayer),
            ironsmith::events::phase::BeginningOfCleanupStepEvent::new(actor)
        );
    }
    assert!(
        mismatches.is_empty(),
        "unexpected trigger matches: {mismatches:?}"
    );
}

#[test]
fn loss_triggers_use_the_chosen_player_and_team_before_departure() {
    use ironsmith::cards::builders::CardDefinitionBuilder;
    use ironsmith::{Ability, Effect, TriggerQueue};

    let seats = [PlayerId(0), PlayerId(1), PlayerId(2), PlayerId(3)];
    let [alice, bob, carol, dan] = seats;
    let mut setup = GameState::new(seats.map(|p| p.0.to_string()).to_vec(), 20);
    setup
        .set_teams(vec![vec![alice, dan], vec![bob, carol]])
        .unwrap();
    setup
        .enable_limited_range_of_influence(seats.to_vec(), vec![1; 4])
        .unwrap();
    setup.set_monarch(Some(bob)).unwrap();
    setup.write_life_total(bob, 24);
    let observers = [
        PlayerFilter::ChosenPlayer,
        PlayerFilter::Opponent,
        PlayerFilter::Teammate,
        PlayerFilter::Monarch,
        PlayerFilter::MostLifeTied,
    ]
    .map(|filter| {
        let card = CardDefinitionBuilder::new(CardId::new(), "Loss observer")
            .card_types(vec![CardType::Enchantment])
            .with_ability(Ability::triggered(
                Trigger::player_loses_game(filter),
                vec![Effect::gain_life(1)],
            ))
            .build();
        let permanent = setup.create_object_from_definition(&card, alice, Zone::Battlefield);
        setup.set_chosen_player(permanent, bob);
        permanent
    });
    for (departing, expected) in [
        (bob, [true, true, false, true, true]),
        (carol, [false; 5]),
        (dan, [false, false, true, false, false]),
    ] {
        let mut game = setup.clone();
        assert!(game.mark_player_lost(departing).unwrap());
        let mut queue = TriggerQueue::new();
        ironsmith::game_loop::try_drain_pending_trigger_events(&mut game, &mut queue).unwrap();
        assert_eq!(
            observers.map(|source| queue.entries.iter().any(|entry| entry.source == source)),
            expected
        );
        ironsmith::game_loop::put_triggers_on_stack(&mut game, &mut queue).unwrap();
        for _ in expected.into_iter().filter(|matched| *matched) {
            ironsmith::game_loop::resolve_stack_entry(&mut game).unwrap();
        }
        assert_eq!(
            game.player(alice).unwrap().life,
            20 + expected.into_iter().filter(|matched| *matched).count() as i32
        );
    }

    // Dan would have the most life if Bob left first. Both losses use the
    // standings from before either player left (CR 603.10f).
    setup.write_life_total(dan, 23);
    setup.mark_players_lost_simultaneously(&[dan, bob]).unwrap();
    let mut queue = TriggerQueue::new();
    ironsmith::game_loop::try_drain_pending_trigger_events(&mut setup, &mut queue).unwrap();
    for (source, expected_player) in observers.into_iter().zip([bob, bob, dan, bob, bob]) {
        let players: Vec<_> = queue
            .entries
            .iter()
            .filter(|entry| entry.source == source)
            .map(|entry| {
                entry
                    .triggering_event
                    .downcast::<ironsmith::events::PlayerLosesGameEvent>()
                    .unwrap()
                    .player
            })
            .collect();
        assert_eq!(players, [expected_player]);
    }
}

#[test]
fn a_foreign_hand_land_must_use_the_grant_and_its_entry_condition() {
    use ironsmith::decision::AutoPassDecisionMaker;
    use ironsmith::grant_registry::{GrantSource, PlayFromConstraints};
    use ironsmith::special_actions::{SpecialAction, can_perform_check, perform};

    let [alice, bob] = [PlayerId(0), PlayerId(1)];
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    game.turn.phase = ironsmith::Phase::FirstMain;
    game.turn.step = None;
    game.turn.priority_player = Some(alice);
    let land = CardBuilder::new(CardId::new(), "Test land")
        .card_types(vec![CardType::Land])
        .build();
    let card = game.create_object_from_card(&land, bob, Zone::Hand);
    let action = SpecialAction::PlayLand { card_id: card };
    assert!(can_perform_check(&action, &game, alice).is_err());
    let source_id = game.new_object_id();
    game.effect_store.grant_registry.grant_play_from_to_card(
        card,
        Zone::Hand,
        alice,
        PlayFromConstraints {
            lands_enter_tapped: true,
            ..Default::default()
        },
        GrantSource::Effect {
            source_id,
            expires_end_of_turn: game.turn.turn_number,
        },
    );
    assert!(can_perform_check(&action, &game, alice).is_ok());
    perform(action, &mut game, alice, &mut AutoPassDecisionMaker).unwrap();
    let [played] = game.battlefield.as_slice() else {
        panic!("one land should have entered");
    };
    let permanent = game.object(*played).unwrap();
    assert_eq!(permanent.owner, bob);
    assert_eq!(game.controller_of(permanent), alice);
    assert!(
        game.is_tapped(*played),
        "the land must enter tapped under the only applicable permission"
    );
}

#[test]
fn tapping_a_land_for_someone_else_binds_the_activator_and_recipient_separately() {
    use ironsmith::cards::builders::CardDefinitionBuilder;
    use ironsmith::{Ability, Effect};

    let [alice, bob] = [PlayerId(0), PlayerId(1)];
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let land = CardBuilder::new(CardId::new(), "Test land")
        .card_types(vec![CardType::Land])
        .build();
    let source = game.create_object_from_card(&land, alice, Zone::Battlefield);
    let observers = [
        Trigger::player_taps_for_mana(PlayerFilter::You, ObjectFilter::land()),
        Trigger::player_taps_for_mana(PlayerFilter::Opponent, ObjectFilter::land()),
        Trigger::player_adds_mana_from_source(PlayerFilter::You, ObjectFilter::land()),
        Trigger::player_adds_mana_from_source(PlayerFilter::Opponent, ObjectFilter::land()),
        Trigger::either(
            Trigger::player_taps_for_mana(PlayerFilter::Any, ObjectFilter::land()),
            Trigger::this_dies(),
        ),
    ]
    .map(|trigger| {
        let card = CardDefinitionBuilder::new(CardId::new(), "Mana observer")
            .card_types(vec![CardType::Enchantment])
            .with_ability(Ability::triggered(
                trigger,
                vec![Effect::gain_life_player(
                    1,
                    ironsmith::target::ChooseSpec::Player(PlayerFilter::IteratedPlayer),
                )],
            ))
            .build();
        game.create_object_from_definition(&card, alice, Zone::Battlefield)
    });
    let event = TriggerEvent::new_with_provenance(
        ManaAddedEvent::new(source, alice, bob, vec![ManaSymbol::Green])
            .with_production_provenance(ManaProductionProvenance::TappedSourceForMana),
        Default::default(),
    );
    let entries = check_triggers(&game, &event);
    let observed = observers.map(|source| {
        entries
            .iter()
            .find(|entry| entry.source == source)
            .map(|entry| {
                (
                    entry.triggering_event.trigger_player(),
                    entry.triggering_event.player(),
                )
            })
    });
    assert_eq!(
        observed,
        [
            Some((Some(alice), Some(bob))),
            None,
            None,
            Some((Some(bob), Some(bob))),
            Some((Some(alice), Some(bob)))
        ]
    );
    let mut queue = ironsmith::TriggerQueue::new();
    for entry in entries {
        queue.add(entry);
    }
    ironsmith::game_loop::put_triggers_on_stack(&mut game, &mut queue).unwrap();
    for _ in 0..3 {
        ironsmith::game_loop::resolve_stack_entry(&mut game).unwrap();
    }
    assert_eq!(
        game.player(alice).unwrap().life,
        22,
        "both tap triggers refer to Alice"
    );
    assert_eq!(
        game.player(bob).unwrap().life,
        21,
        "the mana receipt refers to Bob"
    );
}

#[test]
fn turn_step_triggers_follow_the_monarch_when_the_designation_changes_hands() {
    use PlayerFilter::Monarch;
    use ironsmith::events::phase::*;

    let [alice, bob] = [PlayerId(0), PlayerId(1)];
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let card = CardBuilder::new(CardId::new(), "Step observer")
        .card_types(vec![CardType::Enchantment])
        .build();
    let source = game.create_object_from_card(&card, alice, Zone::Battlefield);
    let mut mismatches = Vec::new();
    for monarch in [alice, bob] {
        game.set_monarch(Some(monarch)).unwrap();
        for actor in [alice, bob] {
            game.turn.active_player = actor;
            let ctx = TriggerContext::for_source(source, alice, &game);
            macro_rules! check {
                ($matcher:expr, $event:expr) => {{
                    let matcher = $matcher;
                    let event = TriggerEvent::new_with_provenance($event, Default::default());
                    if matcher.matches(&event, &ctx) != (actor == monarch) {
                        mismatches.push((event.kind(), actor, monarch));
                    }
                }};
            }
            check!(
                AsPermanentsUntapTrigger::new(Monarch, false),
                PermanentsUntapStepEvent::new(actor)
            );
            check!(
                BeginningOfUpkeepTrigger::new(Monarch),
                BeginningOfUpkeepEvent::new(actor)
            );
            check!(
                BeginningOfDrawStepTrigger::new(Monarch),
                BeginningOfDrawStepEvent::new(actor)
            );
            check!(
                BeginningOfMainPhaseTrigger::new(Monarch, MainPhaseType::Precombat),
                BeginningOfPrecombatMainPhaseEvent::new(actor)
            );
            check!(
                BeginningOfCombatTrigger::new(Monarch),
                BeginningOfCombatEvent::new(actor)
            );
            check!(
                BeginningOfDeclareAttackersStepTrigger::new(Monarch),
                BeginningOfDeclareAttackersStepEvent::new(actor)
            );
            check!(
                BeginningOfMainPhaseTrigger::new(Monarch, MainPhaseType::Postcombat),
                BeginningOfPostcombatMainPhaseEvent::new(actor)
            );
            check!(
                BeginningOfEndStepTrigger::new(Monarch),
                BeginningOfEndStepEvent::new(actor)
            );
        }
    }
    assert!(
        mismatches.is_empty(),
        "incorrect monarch step triggers: {mismatches:?}"
    );
}
