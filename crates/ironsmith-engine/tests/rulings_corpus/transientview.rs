//! Visibility at the engine event boundary. These checks cannot inspect client rendering.
use super::*;
use ironsmith::{
    Ability, StackEntry, StaticAbility,
    decision::SelectFirstDecisionMaker,
    game_loop::resolve_stack_entry_with,
    game_state::{HiddenCardInfo, HiddenInfoOperation},
};
fn resolve(g: &mut GameState, c: &Case) {
    let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(src, A));
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn card(name: &str) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Land])
        .build()
}
pub(super) fn run(c: &Case) {
    if c.id == 72114 {
        struct Pick(ObjectId);
        impl ironsmith::DecisionMaker for Pick {
            fn decide_objects(
                &mut self,
                _: &GameState,
                _: &ironsmith::decisions::context::SelectObjectsContext,
            ) -> Vec<ObjectId> {
                vec![self.0]
            }
        }
        for seed in 1..=16 {
            let mut g = game();
            g.set_random_seed(seed);
            let watcher = CardDefinitionBuilder::new(CardId::new(), "Observer")
                .card_types(vec![CardType::Artifact])
                .with_ability(Ability::static_ability(
                    StaticAbility::all_players_look_at_your_top_library_card(),
                ))
                .build();
            g.create_object_from_definition(&watcher, A, Zone::Battlefield);
            let chosen = g.create_object_from_definition(&card("Chosen"), A, Zone::Library);
            for name in ["Secret1", "Secret2", "Cover"] {
                g.create_object_from_definition(&card(name), A, Zone::Library);
            }
            g.refresh_continuous_state().unwrap();
            let start = g.public_card_reveals().len();
            let checkpoint = g.crypto_audit_checkpoint();
            let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(src, A));
            resolve_stack_entry_with(&mut g, &mut Pick(chosen))
                .unwrap()
                .expect_complete();
            g.refresh_continuous_state().unwrap();
            let lib = &g.player(A).unwrap().library;
            assert_eq!(lib.len(), 4);
            assert_eq!(g.object(lib[3]).unwrap().name, "Chosen");
            assert!(
                g.crypto_audit_operations_since(checkpoint)
                    .iter()
                    .any(|op| matches!(op, HiddenInfoOperation::LibraryShuffle { player: A, .. }))
            );
            assert!(
                !g.public_card_reveals()
                    .skip(start)
                    .any(|r| r.name.starts_with("Secret"))
            );
            assert!(
                !g.known_library_positions(B, A).contains_key(&lib[2]),
                "second card known after tutor"
            );
        }
    } else if c.id == 24954 {
        let mut seen = std::collections::HashSet::new();
        for seed in 1..=16 {
            let mut g = game();
            g.set_random_seed(seed);
            let entries = ["Alpha", "Beta", "Gamma"].map(|name| {
                let x = g.create_object_from_definition(&card(name), A, Zone::Graveyard);
                assert!(g.physical_card_viewable_by(x, B));
                (x, name)
            });
            resolve(&mut g, c);
            let a = g.player(A).unwrap();
            let missing = entries
                .iter()
                .filter(|(x, _)| !a.graveyard.contains(x))
                .collect::<Vec<_>>();
            assert_eq!(missing.len(), 1);
            assert_eq!(a.hand.len(), 1);
            assert_eq!(g.object(a.hand[0]).unwrap().name, missing[0].1);
            assert!(
                a.graveyard
                    .iter()
                    .all(|x| g.physical_card_viewable_by(*x, B))
            );
            seen.insert(missing[0].1);
        }
        assert!(seen.len() > 1);
    } else {
        for public in [false, true] {
            let mut g = game();
            let ability = if public {
                StaticAbility::all_players_look_at_your_top_library_card()
            } else {
                StaticAbility::look_at_top_card_of_library()
            };
            let watcher = CardDefinitionBuilder::new(CardId::new(), "Observer")
                .card_types(vec![CardType::Artifact])
                .with_ability(Ability::static_ability(ability))
                .build();
            g.create_object_from_definition(&watcher, A, Zone::Battlefield);
            g.create_object_from_definition(&card("Bottom"), A, Zone::Library);
            let second = g.create_object_from_definition(&card("Middle"), A, Zone::Library);
            let key = g.object(second).unwrap().stable_id;
            g.refresh_continuous_state().unwrap();
            let first = g.create_object_from_definition(&card("Cover"), A, Zone::Library);
            g.refresh_continuous_state().unwrap();
            assert_eq!(*g.player(A).unwrap().library.last().unwrap(), first);
            g.set_hidden_card_info(
                second,
                HiddenCardInfo {
                    incarnation: Some(1),
                    owner: A,
                    zone: Zone::Library,
                    slot: 1,
                    commitment: "middle".into(),
                    origin_slot: Some(1),
                    origin_commitment: Some("middle".into()),
                    public_slot: None,
                    public_commitment: None,
                },
            );
            let checkpoint = g.crypto_audit_checkpoint();
            resolve(&mut g, c);
            let result = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&result) && g.is_face_down(result));
            assert_eq!(g.player(A).unwrap().library.len(), 1);
            // Publicly revealed and then concealed cards get a fresh identity on
            // re-exposure. Look for the second card's identity change.
            let log = g.crypto_audit_operations_since(checkpoint);
            let renewed=log.iter().any(|e| matches!(e,HiddenInfoOperation::HiddenMove{old_object_id,from:Zone::Library,to:Zone::Library,..} if *old_object_id==second));
            assert_eq!(renewed, public, "intermediate top before second manifest");
        }
    }
}
