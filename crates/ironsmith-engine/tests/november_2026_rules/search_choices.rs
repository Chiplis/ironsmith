//! CR 701.23a–d. Search admission and legal choices on partially opened libraries.
use ironsmith::card::CardBuilder;
use ironsmith::decisions::context::SelectObjectsContext;
use ironsmith::effects::{SearchLibraryEffect, SearchLibrarySlot, SearchLibrarySlotsEffect};
use ironsmith::{
    CardId, CardType, DecisionMaker, EffectContext, EffectExecutor, GameState, ObjectFilter,
    ObjectId, PlayerFilter, PlayerId, Zone,
};

#[derive(Default)]
struct Searcher {
    select: Option<ObjectId>,
    prompts: Vec<SelectObjectsContext>,
}

impl DecisionMaker for Searcher {
    fn decide_objects(&mut self, _: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
        self.prompts.push(ctx.clone());
        self.select.into_iter().collect()
    }
}

fn game() -> (GameState, PlayerId, ObjectId) {
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let owner = PlayerId(0);
    let source = card(
        &mut game,
        owner,
        "Search",
        CardType::Artifact,
        Zone::Battlefield,
    );
    (game, owner, source)
}

fn card(game: &mut GameState, owner: PlayerId, name: &str, ty: CardType, zone: Zone) -> ObjectId {
    game.create_object_from_card(
        &CardBuilder::new(CardId::new(), name)
            .card_types(vec![ty])
            .build(),
        owner,
        zone,
    )
}

fn effect(slots: bool, filter: ObjectFilter) -> Box<dyn EffectExecutor> {
    if slots {
        Box::new(SearchLibrarySlotsEffect::new(
            vec![SearchLibrarySlot {
                filter,
                optional: false,
            }],
            Zone::Hand,
            PlayerFilter::You,
            PlayerFilter::You,
            false,
            "found",
        ))
    } else {
        Box::new(SearchLibraryEffect::to_hand(
            filter,
            PlayerFilter::You,
            false,
        ))
    }
}

#[test]
fn a_search_peer_accepts_an_unopened_card_alongside_a_known_match() {
    for slots in [false, true] {
        let (mut g, owner, source) = game();
        let known = card(
            &mut g,
            owner,
            "Known creature",
            CardType::Creature,
            Zone::Library,
        );
        let other = card(&mut g, owner, "Known land", CardType::Land, Zone::Library);
        let unopened =
            g.create_hidden_card_placeholder(owner, Zone::Library, 3, "private card".into());
        let mut dm = Searcher {
            select: Some(unopened),
            ..Default::default()
        };
        let filter = ObjectFilter::default().with_type(CardType::Creature);
        let outcome = effect(slots, filter)
            .execute(&mut g, &mut EffectContext::new(source, owner, &mut dm))
            .unwrap();
        let decision = &dm.prompts[0];
        let matches: Vec<_> = decision
            .candidates
            .iter()
            .filter(|c| c.legal)
            .map(|c| c.id)
            .collect();
        assert!(matches.contains(&unopened) && matches.contains(&known));
        assert!(!matches.contains(&other));
        assert!(decision.private_search);
        assert_eq!(decision.min, 0);
        assert_eq!(outcome.objects().unwrap().len(), 1);
        assert!(g.player(owner).unwrap().library.contains(&known));
    }
}

#[test]
fn private_slots_with_a_stated_quality_allow_finding_nothing_regardless_of_matches() {
    for slots in [false, true] {
        for ty in [CardType::Land, CardType::Creature] {
            let (mut g, owner, source) = game();
            let id = card(&mut g, owner, "Inspected card", ty, Zone::Library);
            let mut dm = Searcher::default();
            effect(slots, ObjectFilter::default().with_type(CardType::Creature))
                .execute(&mut g, &mut EffectContext::new(source, owner, &mut dm))
                .unwrap();
            assert_eq!(dm.prompts.len(), 1);
            assert_eq!(dm.prompts[0].min, 0);
            assert!(dm.prompts[0].private_search);
            assert!(g.player(owner).unwrap().library.contains(&id));
        }
    }
}

#[test]
fn a_multi_part_search_reveals_all_the_found_cards_together() {
    #[derive(Default)]
    struct Choose {
        choices: usize,
        public: Vec<(usize, Vec<ObjectId>)>,
    }
    impl DecisionMaker for Choose {
        fn decide_objects(&mut self, _: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
            self.choices += 1;
            assert_ne!(
                ctx.reveal_policy,
                ironsmith::decisions::context::SelectionRevealPolicy::Public
            );
            vec![ctx.candidates.iter().find(|c| c.legal).unwrap().id]
        }
        fn view_cards(
            &mut self,
            _: &GameState,
            viewer: PlayerId,
            ids: &[ObjectId],
            ctx: &ironsmith::decisions::context::ViewCardsContext,
        ) {
            if ctx.public && viewer == PlayerId(1) {
                self.public.push((self.choices, ids.to_vec()));
            }
        }
    }
    let (mut g, owner, source) = game();
    let a = card(&mut g, owner, "Creature", CardType::Creature, Zone::Library);
    let b = card(&mut g, owner, "Land", CardType::Land, Zone::Library);
    let slots = [CardType::Creature, CardType::Land].map(|ty| SearchLibrarySlot {
        filter: ObjectFilter::default().with_type(ty),
        optional: false,
    });
    let effect = SearchLibrarySlotsEffect::new(
        slots.to_vec(),
        Zone::Hand,
        PlayerFilter::You,
        PlayerFilter::You,
        true,
        "found",
    );
    let mut dm = Choose::default();
    effect
        .execute(&mut g, &mut EffectContext::new(source, owner, &mut dm))
        .unwrap();
    assert_eq!(dm.public, vec![(2, vec![a, b])]);
    assert_eq!(g.player(owner).unwrap().hand.len(), 2);
}

#[test]
fn exact_mixed_zone_search_preserves_hidden_choices_and_fills_only_missing_places() {
    use ironsmith::effects::ChooseObjectsEffect;
    for count in [1, 2] {
        let (mut g, owner, source) = game();
        let first = card(
            &mut g,
            owner,
            "First public match",
            CardType::Creature,
            Zone::Graveyard,
        );
        let second = card(
            &mut g,
            owner,
            "Second public match",
            CardType::Creature,
            Zone::Graveyard,
        );
        let private = card(
            &mut g,
            owner,
            "Hidden match",
            CardType::Creature,
            Zone::Library,
        );
        let mut dm = Searcher {
            select: Some(private),
            ..Default::default()
        };
        let effect = ChooseObjectsEffect::new(
            ObjectFilter::default().with_type(CardType::Creature),
            count,
            PlayerFilter::You,
            "found",
        )
        .in_zones(vec![Zone::Graveyard, Zone::Library])
        .as_search();
        let outcome = effect
            .execute(&mut g, &mut EffectContext::new(source, owner, &mut dm))
            .unwrap();
        let found = outcome.objects().unwrap();
        assert_eq!(found.len(), count as usize);
        assert!(found.contains(&private));
        if count == 2 {
            assert!(found.contains(&first) || found.contains(&second));
        }
    }
}

#[test]
fn a_collection_remainder_is_fixed_on_resolution_unless_explicitly_targeted() {
    use ironsmith::ChooseSpec;
    use ironsmith::filter::TaggedOpbjectRelation;
    use ironsmith::game_loop::requires_target_selection;

    let remaining = ObjectFilter::tagged("found")
        .match_tagged("to_hand", TaggedOpbjectRelation::IsNotTaggedObject);
    let reference = ChooseSpec::Object(remaining);
    assert!(!requires_target_selection(&reference));
    assert!(requires_target_selection(&ChooseSpec::Target(Box::new(
        reference
    ))));

    let related =
        ObjectFilter::default().match_tagged("found", TaggedOpbjectRelation::SameNameAsTagged);
    assert!(requires_target_selection(&ChooseSpec::Object(related)));
}

#[test]
fn player_control_prevents_wishing_for_a_sideboard_card_only_while_control_applies() {
    use ironsmith::effects::ChooseObjectsEffect;

    let (mut game, owner, source) = game();
    let wish_card = card(
        &mut game,
        owner,
        "Wish card",
        CardType::Sorcery,
        Zone::OutsideGame,
    );
    let library_card = card(
        &mut game,
        owner,
        "Library card",
        CardType::Sorcery,
        Zone::Library,
    );
    let effect = ChooseObjectsEffect::new(
        ObjectFilter::default().with_type(CardType::Sorcery),
        1,
        PlayerFilter::You,
        "found",
    )
    .in_zones(vec![Zone::Library, Zone::OutsideGame])
    .as_optional_search();
    let control = game.add_scoped_player_control(PlayerId(1), owner, None);
    let mut dm = Searcher {
        select: Some(library_card),
        ..Default::default()
    };
    let found = effect
        .execute(&mut game, &mut EffectContext::new(source, owner, &mut dm))
        .unwrap();
    assert_eq!(found.objects(), Some([library_card].as_slice()));
    assert!(
        !dm.prompts
            .last()
            .unwrap()
            .candidates
            .iter()
            .any(|c| c.id == wish_card)
    );

    dm.select = Some(wish_card);
    if let Ok(found) = effect.execute(&mut game, &mut EffectContext::new(source, owner, &mut dm)) {
        assert!(!found.objects().unwrap_or_default().contains(&wish_card));
    }

    game.remove_scoped_player_control(control);
    let found = effect
        .execute(&mut game, &mut EffectContext::new(source, owner, &mut dm))
        .unwrap();
    assert_eq!(found.objects(), Some([wish_card].as_slice()));
}

#[test]
fn the_rest_excludes_cards_just_moved_but_a_linked_chosen_permanent_is_one_incarnation() {
    use ironsmith::ChooseSpec;
    use ironsmith::effects::helpers::resolve_objects_from_spec;
    use ironsmith::filter::TaggedOpbjectRelation;
    use ironsmith::snapshot::ObjectSnapshot;
    use ironsmith::tag::CHOSEN_OBJECTS_TAG;

    for local_choice in [true, false] {
        let (mut game, owner, source) = game();
        let selected = card(
            &mut game,
            owner,
            "Selected",
            CardType::Creature,
            Zone::Battlefield,
        );
        let other = card(
            &mut game,
            owner,
            "Remainder",
            CardType::Creature,
            Zone::Library,
        );
        let selected_snapshot = ObjectSnapshot::from_object_id(&game, selected).unwrap();
        let other_snapshot = ObjectSnapshot::from_object_id(&game, other).unwrap();
        let mut ctx = EffectContext::new_default(source, owner);
        ctx.set_tagged_objects("found", vec![selected_snapshot.clone(), other_snapshot]);
        if local_choice {
            ctx.set_tagged_objects(CHOSEN_OBJECTS_TAG, vec![selected_snapshot]);
        } else {
            game.set_chosen_object(source, selected_snapshot);
        }
        let moved = game.move_object_by_effect(selected, Zone::Hand).unwrap();
        let remainder = ObjectFilter::tagged("found")
            .match_tagged(CHOSEN_OBJECTS_TAG, TaggedOpbjectRelation::IsNotTaggedObject);
        let result =
            resolve_objects_from_spec(&game, &ChooseSpec::Object(remainder), &ctx).unwrap();
        assert!(result.contains(&other));
        assert_eq!(result.contains(&moved), !local_choice);
    }
}

#[test]
fn a_private_optional_group_requires_two_different_names_and_keeps_the_offer_on_peers() {
    use ironsmith::Effect;
    use ironsmith::decisions::context::BooleanContext;
    use ironsmith::effects::{ChooseObjectsEffect, MayEffect};

    #[derive(Default)]
    struct Offers(Vec<bool>);
    impl DecisionMaker for Offers {
        fn decide_boolean(&mut self, _: &GameState, choice: &BooleanContext) -> bool {
            self.0.push(choice.can_accept);
            false
        }
    }

    for (second, expected) in [(Some("Opt"), false), (Some("Memnite"), true), (None, true)] {
        let (mut game, owner, source) = game();
        card(
            &mut game,
            owner,
            "Opt",
            CardType::Instant,
            Zone::OutsideGame,
        );
        match second {
            Some(name) => {
                card(&mut game, owner, name, CardType::Instant, Zone::OutsideGame);
            }
            None => {
                game.create_hidden_card_placeholder(owner, Zone::OutsideGame, 2, "unopened".into());
            }
        }
        let mut filter = ObjectFilter::default().in_zone(Zone::OutsideGame);
        filter.distinct_names = true;
        let choose = ChooseObjectsEffect::new(filter, 2, PlayerFilter::You, "revealed");
        let effect = MayEffect::new(vec![Effect::new(choose)]);
        let mut dm = Offers::default();
        effect
            .execute(&mut game, &mut EffectContext::new(source, owner, &mut dm))
            .unwrap();
        assert_eq!(dm.0, [expected], "second card {second:?}");
    }
}

#[test]
fn a_controlled_opponent_can_choose_from_another_players_revealed_sideboard_cards() {
    use ironsmith::effects::ChooseObjectsEffect;
    use ironsmith::snapshot::ObjectSnapshot;

    let (mut game, owner, source) = game();
    let opponent = PlayerId(1);
    game.add_scoped_player_control(owner, opponent, None);
    let first = card(
        &mut game,
        owner,
        "Opt",
        CardType::Instant,
        Zone::OutsideGame,
    );
    let second = card(
        &mut game,
        owner,
        "Memnite",
        CardType::Creature,
        Zone::OutsideGame,
    );
    card(
        &mut game,
        opponent,
        "Private card",
        CardType::Instant,
        Zone::OutsideGame,
    );
    let revealed = [first, second]
        .into_iter()
        .map(|id| ObjectSnapshot::from_object_id(&game, id).unwrap())
        .collect();
    let mut dm = Searcher {
        select: Some(second),
        ..Default::default()
    };
    let mut ctx = EffectContext::new(source, owner, &mut dm);
    ctx.set_tagged_objects("revealed", revealed);
    let choice = ChooseObjectsEffect::new(
        ObjectFilter::tagged("revealed").in_zone(Zone::OutsideGame),
        1,
        PlayerFilter::Specific(opponent),
        "chosen",
    );
    let result = choice.execute(&mut game, &mut ctx).unwrap();
    assert_eq!(result.objects(), Some([second].as_slice()));
    let options: Vec<_> = dm
        .prompts
        .last()
        .unwrap()
        .candidates
        .iter()
        .filter(|c| c.legal)
        .map(|c| c.id)
        .collect();
    assert_eq!(options, [first, second]);
}
