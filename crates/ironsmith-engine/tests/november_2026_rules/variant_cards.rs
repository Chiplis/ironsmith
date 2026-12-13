use ironsmith::decision::SelectFirstDecisionMaker;
use ironsmith::{
    AbilityKind, ArchenemyVariant, CardBuilder, CardDefinition, CardId, CardType, CastingMethod,
    GameState, ObjectId, Phase, PlanarCardKind, PlayerId, StackEntry, Target, Zone,
};

const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
const C: PlayerId = PlayerId(2);

fn printed(name: &str) -> CardDefinition {
    let block = match name {
        "Akoum" => {
            "Type: Plane — Zendikar\nPlayers may cast enchantment spells as though they had flash.\nWhenever chaos ensues, destroy target creature that isn't enchanted."
        }
        "All in Good Time" => {
            "Type: Scheme\nWhen you set this scheme in motion, take an extra turn after this one. Schemes can't be set in motion that turn."
        }
        "Celestine Reef" => {
            "Type: Plane — Luvion\nCreatures without flying or islandwalk can't attack.\nWhenever chaos ensues, until a player planeswalks, you can't lose the game and your opponents can't win the game."
        }
        "Lair of the Ashen Idol" => {
            "Type: Plane — Azgol\nAt the beginning of your upkeep, sacrifice a creature. If you can't, planeswalk.\nWhenever chaos ensues, any number of target players each create a 2/2 black Zombie creature token."
        }
        "Mortal Flesh Is Weak" => {
            "Type: Scheme\nWhen you set this scheme in motion, each opponent's life total becomes the lowest life total among your opponents."
        }
        "Plots That Span Centuries" => {
            "Type: Scheme\nWhen you set this scheme in motion, the next time you would set a scheme in motion, set three schemes in motion instead."
        }
        "Ten Wizards Mountain" => {
            "Type: Plane — Shenmeng\nWhenever you roll the planar die, put a +1/+1 counter on up to one target creature.\nWhenever chaos ensues, creatures you control gain flying until end of turn."
        }
        "The Mighty Will Fall" => {
            "Type: Scheme\nWhen you set this scheme in motion, choose an opponent with the highest life total among your opponents. That player loses 7 life."
        }
        _ => panic!("unknown fixture {name}"),
    };
    ironsmith_compiler_runtime::compile_to_runtime_definition(name, block, false)
        .unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn fixture(name: &str) -> (GameState, ObjectId) {
    let definition = printed(name);
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into(), "Cara".into()], 20);
    let kind = definition.card.card_types[0];
    let size = if kind == CardType::Scheme { 20 } else { 30 };
    let mut deck: Vec<_> = (1..size)
        .map(|i| {
            CardDefinition::new(
                CardBuilder::new(CardId::new(), format!("Fixture {i}"))
                    .card_types(vec![kind])
                    .build(),
            )
        })
        .collect();
    deck.push(definition);
    if kind == CardType::Scheme {
        let text = &deck.last().unwrap().canonical_text;
        assert!(
            text.starts_with("When you set this scheme in motion"),
            "{text}"
        );
        game.enable_archenemy(ArchenemyVariant::Default, vec![(A, deck)])
            .unwrap();
        let top = game
            .scheme_deck(A)
            .unwrap()
            .iter()
            .position(|id| game.object(*id).unwrap().name == name)
            .unwrap();
        let deck = game
            .archenemy
            .as_mut()
            .unwrap()
            .scheme_decks
            .get_mut(&A)
            .unwrap();
        let id = deck.remove(top);
        deck.push(id);
        assert_eq!(game.set_scheme_in_motion(A).unwrap(), id);
        (game, id)
    } else {
        let deck = deck
            .into_iter()
            .map(|d| (d, PlanarCardKind::Plane))
            .collect();
        game.enable_planechase_communal(deck).unwrap();
        let top = game
            .planar_deck(A)
            .unwrap()
            .iter()
            .position(|id| game.object(*id).unwrap().name == name)
            .unwrap();
        let deck = game
            .planechase
            .as_mut()
            .unwrap()
            .communal_deck
            .as_mut()
            .unwrap();
        let id = deck.remove(top);
        deck.push(id);
        assert_eq!(game.reveal_starting_plane().unwrap(), id);
        (game, id)
    }
}

// Resolve the published ability with its actual target specifications.
fn resolve(game: &mut GameState, id: ObjectId, trigger_index: usize, targets: &[Target]) {
    let program = game
        .object(id)
        .unwrap()
        .abilities
        .iter()
        .filter_map(|ability| match &ability.kind {
            AbilityKind::Triggered(t) => Some(t.effects.clone()),
            _ => None,
        })
        .nth(trigger_index)
        .unwrap();
    let specs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        game,
        &program,
        A,
        Some(id),
        None,
    );
    let mut entry = StackEntry::ability(id, A, program);
    if let [req] = specs.as_slice() {
        assert!(
            targets
                .iter()
                .all(|target| req.legal_targets.contains(target))
        );
        entry.targets = targets.to_vec();
        entry
            .target_assignments
            .push(ironsmith::game_state::TargetAssignment {
                spec: req.spec.clone(),
                range: 0..targets.len(),
            });
    } else {
        assert!(specs.is_empty() && targets.is_empty());
    }
    game.push_to_stack(entry);
    ironsmith::game_loop::resolve_stack_entry_with(game, &mut SelectFirstDecisionMaker).unwrap().expect_complete();
    game.update_cant_effects();
}

#[test]
fn schemes_compare_only_opponents_life_totals_and_allow_ties() {
    let (mut game, id) = fixture("Mortal Flesh Is Weak");
    for (player, life) in [(A, 2), (B, 11), (C, 7)] {
        game.player_mut(player).unwrap().life = life;
    }
    resolve(&mut game, id, 0, &[]);
    assert_eq!([A, B, C].map(|p| game.player(p).unwrap().life), [2, 7, 7]);

    for (before, expected) in [([40, 5, 9], [40, 5, 2]), ([40, 12, 12], [40, 5, 12])] {
        let (mut game, id) = fixture("The Mighty Will Fall");
        for (p, n) in [A, B, C].into_iter().zip(before) {
            game.player_mut(p).unwrap().life = n;
        }
        resolve(&mut game, id, 0, &[]);
        let actual = [A, B, C].map(|p| game.player(p).unwrap().life);
        assert!(actual == expected || (before[1] == before[2] && actual == [40, 12, 5]));
    }
}

#[test]
fn a_one_shot_scheme_replacement_applies_to_the_next_action_and_each_scheme_is_distinct() {
    for registrations in [1, 2] {
        let (mut game, id) = fixture("Plots That Span Centuries");
        for _ in 0..registrations {
            resolve(&mut game, id, 0, &[]);
        }
        let top = *game.scheme_deck(A).unwrap().last().unwrap();
        let before = game.face_up_schemes().len();
        let mut runner =
            ironsmith::TurnRunner::from_state_for_sync(ironsmith::TurnRunnerState::FirstMain);
        let mut queue = ironsmith::TriggerQueue::new();
        runner.advance(&mut game, &mut queue).unwrap();
        let turned_up = &game.face_up_schemes()[before..];
        assert_eq!(turned_up[0], top);
        assert_eq!(turned_up.len(), 1 + 2 * registrations);
        assert_eq!(
            turned_up
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len(),
            turned_up.len()
        );
        let before = game.face_up_schemes().len();
        game.set_scheme_in_motion(A).unwrap();
        assert_eq!(game.face_up_schemes().len() - before, 1);
    }
}

#[test]
fn scheme_prohibition_applies_only_during_the_extra_turn_it_created() {
    let (mut game, id) = fixture("All in Good Time");
    resolve(&mut game, id, 0, &[]);
    game.turn_store.extra_turns.push(A);
    assert!(game.set_scheme_in_motion(A).is_ok());
    for forbidden in [false, true, false] {
        game.next_turn();
        game.update_cant_effects();
        assert_eq!(game.set_scheme_in_motion(A).is_err(), forbidden);
        if forbidden {
            let count = game.face_up_schemes().len();
            let mut runner =
                ironsmith::TurnRunner::from_state_for_sync(ironsmith::TurnRunnerState::FirstMain);
            runner
                .advance(&mut game, &mut ironsmith::TriggerQueue::new())
                .unwrap();
            assert_eq!(game.face_up_schemes().len(), count);
        }
    }
}

#[test]
fn planar_chaos_protection_expires_on_the_next_planeswalk() {
    let (mut game, id) = fixture("Celestine Reef");
    for (name, keyword, allowed) in [
        ("Walker", "", false),
        ("Flier", "Flying", true),
        ("Islandwalker", "Islandwalk", true),
    ] {
        let block = format!("Type: Creature — Human\nPower/Toughness: 1/1\n{keyword}");
        let card =
            ironsmith_compiler_runtime::compile_to_runtime_definition(name, &block, false).unwrap();
        let creature = game.create_object_from_definition(&card, A, Zone::Battlefield);
        game.refresh_continuous_state().unwrap();
        game.update_cant_effects();
        assert_eq!(game.can_attack(creature), allowed, "{name}");
    }
    resolve(&mut game, id, 0, &[]);
    assert!(!game.can_lose_game(A) && !game.can_win_game(B) && !game.can_win_game(C));
    assert!(game.can_win_game(A) && game.can_lose_game(B));
    game.next_turn();
    game.update_cant_effects();
    assert!(!game.can_lose_game(A));
    game.planeswalk(B, id).unwrap();
    game.update_cant_effects();
    assert!(game.can_lose_game(A) && game.can_win_game(B) && game.can_win_game(C));
}

#[test]
fn any_number_of_target_players_each_creates_one_zombie() {
    let (mut game, id) = fixture("Lair of the Ashen Idol");
    resolve(&mut game, id, 1, &[]);
    assert!(game.battlefield.is_empty());
    resolve(&mut game, id, 1, &[Target::Player(A), Target::Player(C)]);
    assert_eq!(game.battlefield.len(), 2);
    for player in [A, C] {
        assert!(game.battlefield.iter().any(|id| {
            let obj = game.object(*id).unwrap();
            obj.name.contains("Zombie")
                && game.controller_of(obj) == player
                && obj.subtypes.contains(&ironsmith::Subtype::Zombie)
                && game.current_colors(*id) == Some(ironsmith::color::ColorSet::BLACK)
                && game.current_power(*id) == Some(2)
                && game.current_toughness(*id) == Some(2)
        }));
    }
}

#[test]
fn plane_allows_every_player_to_cast_only_enchantments_at_instant_speed() {
    let (mut game, _) = fixture("Akoum");
    game.turn.phase = Phase::Combat;
    game.refresh_continuous_state().unwrap();
    for player in [A, B] {
        game.turn.priority_player = Some(player);
        for (kind, legal) in [(CardType::Enchantment, true), (CardType::Creature, false)] {
            let def = CardDefinition::new(
                CardBuilder::new(CardId::new(), "Free spell")
                    .card_types(vec![kind])
                    .mana_cost(ironsmith::ManaCost::from_symbols(vec![]))
                    .build(),
            );
            let id = game.create_object_from_definition(&def, player, Zone::Hand);
            assert_eq!(
                ironsmith::decision::can_cast_spell(
                    &game,
                    player,
                    game.object(id).unwrap(),
                    &CastingMethod::Normal
                ),
                legal
            );
        }
    }
}

#[test]
fn only_a_planar_die_triggers_the_plane_on_its_controllers_roll() {
    use ironsmith::events::other::DieRolledEvent;
    let (game, id) = fixture("Ten Wizards Mountain");
    for face in 1..=6 {
        for (event, expected) in [
            (DieRolledEvent::new_planar(A, id, face), true),
            (DieRolledEvent::new_planar(B, id, face), false),
            (DieRolledEvent::new(A, id, face, 6), false),
        ] {
            let event = ironsmith::TriggerEvent::new_with_provenance(event, Default::default());
            assert_eq!(
                !ironsmith::check_triggers(&game, &event).is_empty(),
                expected
            );
        }
    }
}
