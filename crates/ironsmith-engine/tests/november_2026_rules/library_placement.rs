use ironsmith::cards::builders::CardDefinitionBuilder;
use ironsmith::decisions::context::OrderContext;
use ironsmith::effects::{MoveToLibraryNthFromTopEffect, MoveToZoneEffect};
use ironsmith::{
    CardDefinition, CardId, CardType, ChooseSpec, DecisionMaker, EffectContext, EffectExecutor,
    GameState, ObjectFilter, ObjectId, PlayerId, PowerToughness, Zone,
};

fn creature(name: &str) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build()
}

#[derive(Default)]
struct Arrange {
    choices: Vec<(PlayerId, Vec<String>)>,
    pause: Option<PlayerId>,
    pending: bool,
}
impl DecisionMaker for Arrange {
    fn decide_order(&mut self, _: &GameState, ctx: &OrderContext) -> Vec<ObjectId> {
        let mut items = ctx.items.clone();
        items.sort_by(|a, b| a.1.cmp(&b.1));
        self.choices.push((
            ctx.player,
            items.iter().map(|(_, name)| name.clone()).collect(),
        ));
        self.pending = self.pause == Some(ctx.player);
        items.into_iter().map(|(id, _)| id).collect()
    }
    fn awaiting_choice(&self) -> bool {
        self.pending
    }
}

#[test]
fn owners_choose_in_apnap_order_and_a_suspended_choice_preserves_every_zone() {
    let a = PlayerId(0);
    let b = PlayerId(1);
    for active in [a, b] {
        for top in [false, true] {
            let mut g = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
            g.turn.active_player = active;
            for owner in [b, a] {
                for name in ["Zinc", "Amber"] {
                    let id =
                        g.create_object_from_definition(&creature(name), owner, Zone::Battlefield);
                    g.set_current_controller(id, if owner == a { b } else { a })
                        .unwrap();
                }
            }
            let source = g.battlefield[0];
            let movement = MoveToZoneEffect::new(
                ChooseSpec::all(ObjectFilter::creature()),
                Zone::Library,
                top,
            );
            let second = if active == a { b } else { a };
            let mut dm = Arrange {
                pause: Some(second),
                ..Default::default()
            };
            movement
                .execute(
                    &mut g,
                    &mut EffectContext::new_default(source, a).with_decision_maker(&mut dm),
                )
                .unwrap();
            assert!(dm.pending);
            assert_eq!(g.battlefield.len(), 4);
            assert!(g.players.iter().all(|p| p.library.is_empty()));
            let mut dm = Arrange::default();
            movement
                .execute(
                    &mut g,
                    &mut EffectContext::new_default(source, a).with_decision_maker(&mut dm),
                )
                .unwrap();
            assert_eq!(
                dm.choices.iter().map(|(p, _)| *p).collect::<Vec<_>>(),
                [active, second]
            );
            for owner in [a, b] {
                let viewer = if owner == a { b } else { a };
                let private = g.known_library_positions(owner, owner);
                let public = g.known_library_positions(viewer, owner);
                let names = g
                    .player(owner)
                    .unwrap()
                    .library
                    .iter()
                    .rev()
                    .enumerate()
                    .map(|(i, id)| {
                        assert_eq!(private[id], (i, i));
                        assert_eq!(public[id], (0, 1));
                        g.object(*id).unwrap().name.to_string()
                    })
                    .collect::<Vec<_>>();
                assert_eq!(names, ["Amber", "Zinc"]);
            }
            g.validate_zone_consistency().unwrap();
        }
    }
}

#[test]
fn split_cards_interleave_with_other_arrivals_and_tokens_do_not_require_a_choice() {
    let owner = PlayerId(1);
    for top in [false, true] {
        for meld in [false, true] {
            let mut g = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
            let source =
                g.create_object_from_definition(&creature("Middle"), owner, Zone::Battlefield);
            g.create_token_object_from_definition(&creature("Token"), owner, Zone::Battlefield);
            if meld {
                let body = g.create_object_from_definition(
                    &creature("Melded permanent"),
                    owner,
                    Zone::Battlefield,
                );
                let components = ["Zinc", "Amber"].map(|name| {
                    g.register_linked_face_definition(&creature(name));
                    ironsmith::game_state::MeldComponentState {
                        stable_id: ironsmith::ids::StableId::from_object_id(g.new_object_id()),
                        owner,
                        name: name.into(),
                    }
                });
                g.set_melded_permanent(body, components.to_vec());
            }
            let mut dm = Arrange::default();
            MoveToZoneEffect::new(
                ChooseSpec::all(ObjectFilter::creature()),
                Zone::Library,
                top,
            )
            .execute(
                &mut g,
                &mut EffectContext::new_default(source, PlayerId(0)).with_decision_maker(&mut dm),
            )
            .unwrap();
            let cards = g
                .player(owner)
                .unwrap()
                .library
                .iter()
                .rev()
                .filter_map(|id| {
                    let o = g.object(*id)?;
                    (o.kind == ironsmith::object::ObjectKind::Card).then(|| o.name.to_string())
                })
                .collect::<Vec<_>>();
            if meld {
                assert_eq!(
                    dm.choices,
                    [(owner, vec!["Amber".into(), "Middle".into(), "Zinc".into()])]
                );
                assert_eq!(cards, ["Amber", "Middle", "Zinc"]);
            } else {
                assert!(dm.choices.is_empty());
                assert_eq!(cards, ["Middle"]);
            }
            g.validate_zone_consistency().unwrap();
        }
    }
}

#[test]
fn simultaneous_fixed_position_arrivals_form_one_privately_ordered_block() {
    let owner = PlayerId(0);
    for other_cards in [0, 1, 2, 5] {
        for n in [1, 2, 3, 7] {
            let mut g = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
            for _ in 0..other_cards {
                g.create_object_from_definition(&creature("Filler"), owner, Zone::Library);
            }
            for name in ["Zinc", "Amber", "Middle"] {
                g.create_object_from_definition(&creature(name), owner, Zone::Battlefield);
            }
            let source = g.battlefield[0];
            let mut dm = Arrange::default();
            MoveToLibraryNthFromTopEffect::new(ChooseSpec::all(ObjectFilter::creature()), n.into())
                .execute(
                    &mut g,
                    &mut EffectContext::new_default(source, owner).with_decision_maker(&mut dm),
                )
                .unwrap();
            assert_eq!(dm.choices.len(), 1);
            let first = (n as usize - 1).min(other_cards);
            let mut expected = vec!["Filler"; other_cards];
            expected.splice(first..first, ["Amber", "Middle", "Zinc"]);
            let library = g
                .player(owner)
                .unwrap()
                .library
                .iter()
                .rev()
                .map(|id| g.object(*id).unwrap().name.to_string())
                .collect::<Vec<_>>();
            assert_eq!(library, expected);
            let public = g.known_library_positions(PlayerId(1), owner);
            assert_eq!(public.len(), 3);
            assert!(public.values().all(|v| *v == (first, first + 2)));
            g.validate_zone_consistency().unwrap();
        }
    }
}

#[test]
fn per_object_library_destinations_are_chosen_by_all_owners_before_any_departure() {
    use ironsmith::Effect;
    use ironsmith::decisions::context::SelectOptionsContext;
    use ironsmith::effects::{ForEachObject, MoveToLibraryTopOrBottomChoiceEffect};
    #[derive(Default)]
    struct Destinations {
        prompts: Vec<(PlayerId, usize)>,
        groups: Vec<PlayerId>,
    }
    impl DecisionMaker for Destinations {
        fn decide_options(&mut self, game: &GameState, ctx: &SelectOptionsContext) -> Vec<usize> {
            self.prompts.push((ctx.player, game.battlefield.len()));
            vec![0]
        }
        fn decide_order(&mut self, _: &GameState, ctx: &OrderContext) -> Vec<ObjectId> {
            self.groups.push(ctx.player);
            ctx.items.iter().rev().map(|(id, _)| *id).collect()
        }
    }
    let (a, b) = (PlayerId(0), PlayerId(1));
    for active in [a, b] {
        let mut g = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        g.turn.active_player = active;
        let second = if active == a { b } else { a };
        for (seat, name) in [
            (second, "Left"),
            (active, "Amber"),
            (second, "Right"),
            (active, "Zinc"),
        ] {
            let id = g.create_object_from_definition(&creature(name), seat, Zone::Battlefield);
            g.set_current_controller(id, active).unwrap();
        }
        let source = g.battlefield[0];
        let mut dm = Destinations::default();
        let movement = MoveToLibraryTopOrBottomChoiceEffect::new(ChooseSpec::Iterated);
        ForEachObject::new(ObjectFilter::creature(), vec![Effect::new(movement)])
            .execute(
                &mut g,
                &mut EffectContext::new_default(source, active).with_decision_maker(&mut dm),
            )
            .unwrap();
        assert_eq!(
            dm.prompts,
            [(active, 4), (active, 4), (second, 4), (second, 4)]
        );
        assert_eq!(dm.groups, [active, second]);
        for owner in [active, second] {
            assert_eq!(g.player(owner).unwrap().library.len(), 2);
            let observer = if owner == a { b } else { a };
            assert!(
                g.known_library_positions(observer, owner)
                    .values()
                    .all(|v| *v == (0, 1))
            );
        }
    }
}

#[test]
fn commander_redirection_excludes_only_the_card_that_chooses_the_command_zone() {
    use ironsmith::decisions::context::BooleanContext;
    #[derive(Default)]
    struct CommanderChoice {
        accept: bool,
        arrange: Arrange,
    }
    impl DecisionMaker for CommanderChoice {
        fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
            self.accept
        }
        fn decide_order(&mut self, g: &GameState, ctx: &OrderContext) -> Vec<ObjectId> {
            self.arrange.decide_order(g, ctx)
        }
    }
    let owner = PlayerId(1);
    for redirect in [false, true] {
        let mut g = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let commander =
            g.create_object_from_definition(&creature("Zinc"), owner, Zone::Battlefield);
        g.set_as_commander(commander, owner);
        let card = g.create_object_from_definition(&creature("Amber"), owner, Zone::Battlefield);
        let mut dm = CommanderChoice {
            accept: redirect,
            ..Default::default()
        };
        MoveToZoneEffect::new(
            ChooseSpec::all(ObjectFilter::creature()),
            Zone::Library,
            false,
        )
        .execute(
            &mut g,
            &mut EffectContext::new_default(card, PlayerId(0)).with_decision_maker(&mut dm),
        )
        .unwrap();
        assert_eq!(dm.arrange.choices.len(), usize::from(!redirect));
        assert_eq!(g.command_zone.len(), usize::from(redirect));
        assert_eq!(
            g.player(owner).unwrap().library.len(),
            if redirect { 1 } else { 2 }
        );
        let public = g.known_library_positions(PlayerId(0), owner);
        assert_eq!(public.len(), if redirect { 1 } else { 2 });
        assert!(
            public
                .values()
                .all(|range| *range == (0, usize::from(!redirect)))
        );
    }
}

#[test]
fn private_ordering_preserves_only_the_faces_each_viewer_could_identify() {
    #[derive(Default)]
    struct Inspect(Vec<(String, bool)>);
    impl DecisionMaker for Inspect {
        fn decide_order(&mut self, game: &GameState, ctx: &OrderContext) -> Vec<ObjectId> {
            self.0 = ctx
                .items
                .iter()
                .map(|(handle, label)| (label.clone(), game.object(*handle).is_some()))
                .collect();
            ctx.items.iter().rev().map(|(handle, _)| *handle).collect()
        }
    }
    let owner = PlayerId(1);
    let other = PlayerId(0);
    for from in [Zone::Library, Zone::Exile] {
        for known in [false, true] {
            // Nth-position moves from exile and ordinary bottom placement share the privacy contract.
            for nth in [false, true] {
                let mut g = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
                let source =
                    g.create_object_from_definition(&creature("Source"), other, Zone::Battlefield);
                for name in ["Secret", "Recognizable"] {
                    let id = g.create_object_from_definition(&creature(name), owner, from);
                    if from == Zone::Exile {
                        g.set_face_down(id);
                        if known && name == "Recognizable" {
                            g.grant_face_down_exile_view(id, owner);
                            g.grant_face_down_exile_view(id, other);
                        }
                    } else if known && name == "Recognizable" {
                        for viewer in [owner, other] {
                            g.remember_library_group(viewer, owner, &[id], false);
                        }
                    }
                }
                let select = ChooseSpec::all(ObjectFilter::default().in_zone(from));
                let mut dm = Inspect::default();
                let mut ctx =
                    EffectContext::new_default(source, other).with_decision_maker(&mut dm);
                if nth {
                    MoveToLibraryNthFromTopEffect::new(select, 2.into())
                        .execute(&mut g, &mut ctx)
                        .unwrap();
                } else {
                    MoveToZoneEffect::new(select, Zone::Library, false)
                        .execute(&mut g, &mut ctx)
                        .unwrap();
                }
                assert_eq!(dm.0.len(), 2);
                assert!(
                    dm.0.iter()
                        .all(|(label, real)| *real == (known && label == "Recognizable"))
                );
                assert!(!dm.0.iter().any(|(label, _)| label == "Secret"));
                for viewer in [owner, other] {
                    let remembered = g.known_library_positions(viewer, owner);
                    assert_eq!(remembered.len(), usize::from(known));
                    for (id, bounds) in remembered {
                        assert_eq!(g.object(id).unwrap().name.as_str(), "Recognizable");
                        if viewer == owner {
                            assert_eq!(bounds.0, bounds.1);
                        } else {
                            assert_eq!(bounds, (0, 1));
                        }
                    }
                }
            }
        }
    }
}
