//! Complete frozen cards: attached stat bonuses compose with quoted grants.
#[path = "p01_support/mod.rs"]
mod support;

#[test]
fn complete_attached_grants_compile_loss_free_on_both_routes() {
    let rows: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../fixtures/cf8_attached_quoted_grants.json.fixture"
    )).unwrap();
    for row in rows {
        support::definitions_for_text(row["name"].as_str().unwrap(), row["text"].as_str().unwrap());
    }
}

#[test]
fn quoted_trigger_and_keyword_apply_to_the_enchanted_host_together() {
    use ironsmith::ability::AbilityKind;
    use ironsmith::static_abilities::StaticAbilityId;
    use ironsmith::{GameState, PlayerId, Zone};
    let player = PlayerId(0);
    for aura in support::definitions_for_text("Staggering Insight", "Mana cost: {W}{U}\nType: Enchantment — Aura\nEnchant creature\nEnchanted creature gets +1/+1 and has lifelink and \"Whenever this creature deals combat damage to a player, draw a card.\"") {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let bear = ironsmith_compiler_runtime::compile_to_runtime_definition("Bear", "Mana cost: {2}\nType: Creature — Bear\nPower/Toughness: 2/2", false).unwrap();
        let host = game.create_object_from_definition(&bear, player, Zone::Battlefield);
        let other = game.create_object_from_definition(&bear, player, Zone::Battlefield);
        let aura = game.create_object_from_definition(&aura, player, Zone::Battlefield);
        let check = |game: &GameState, id, attached| {
            assert_eq!(game.current_power(id), Some(if attached { 3 } else { 2 }));
            assert_eq!(game.calculated_characteristics(id).unwrap().static_abilities.iter().any(|a| a.id() == StaticAbilityId::Lifelink), attached);
            assert_eq!(game.current_abilities(id).unwrap().iter().any(|a| matches!(&a.kind, AbilityKind::Triggered(_))), attached);
        };
        check(&game, host, false);
        assert!(game.attach_object_to_target(aura, ironsmith::object::AttachmentTarget::Object(host)));
        check(&game, host, true);
        check(&game, other, false);
        game.object_mut(aura).unwrap().attached_to = None;
        game.refresh_continuous_state().unwrap();
        check(&game, host, false);
    }
}

#[test]
fn filtered_entry_reader_does_not_steal_sibling_quoted_grants() {
    for definition in support::definitions_for_text("Master Chef", "Mana cost: {2}{G}\nType: Legendary Enchantment — Background\nCommander creatures you own have \"This creature enters with an additional +1/+1 counter on it\" and \"Other creatures you control enter with an additional +1/+1 counter on them.\"") {
        let text = support::rendered(&definition);
        assert!(text.to_lowercase().contains("commander creatures you own have"), "{text}");
        assert!(text.to_lowercase().contains("other creatures you control"), "second grant lost: {text}");
    }
}

#[test]
fn source_linked_static_permission_stays_separate_from_activation() {
    let rows: Vec<serde_json::Value> = serde_json::from_str(include_str!("../../../fixtures/cf8_attached_quoted_grants.json.fixture")).unwrap();
    let row = rows.iter().find(|row| row["name"] == "Rona, Disciple of Gix").unwrap();
    for definition in support::definitions_for_text(row["name"].as_str().unwrap(), row["text"].as_str().unwrap()) {
        let text = support::rendered(&definition);
        assert!(text.to_lowercase().contains("you may cast spells from among cards exiled with"), "{text}");
        assert!(!text.to_lowercase().contains("cast that card"), "permission must not become an activation followup: {text}");
    }
}

#[test]
fn stat_count_preserves_both_attached_types_and_the_attachment_relation() {
    use ironsmith::{GameState, PlayerId, Zone};
    let player = PlayerId(0);
    let rows: Vec<serde_json::Value> = serde_json::from_str(include_str!("../../../fixtures/cf8_attached_quoted_grants.json.fixture")).unwrap();
    let row = rows.iter().find(|row| row["name"] == "Thran Power Suit").unwrap();
    for suit in support::definitions_for_text(row["name"].as_str().unwrap(), row["text"].as_str().unwrap()) {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let bear = ironsmith_compiler_runtime::compile_to_runtime_definition("Bear", "Mana cost: {2}\nType: Creature — Bear\nPower/Toughness: 2/2", false).unwrap();
        let aura = ironsmith_compiler_runtime::compile_to_runtime_definition("Test Aura", "Mana cost: {W}\nType: Enchantment — Aura\nEnchant creature", false).unwrap();
        let host = game.create_object_from_definition(&bear, player, Zone::Battlefield);
        let suit = game.create_object_from_definition(&suit, player, Zone::Battlefield);
        let aura = game.create_object_from_definition(&aura, player, Zone::Battlefield);
        let unrelated = ironsmith_compiler_runtime::compile_to_runtime_definition("Other Equipment", "Mana cost: {1}\nType: Artifact — Equipment\nEquip {1}", false).unwrap();
        game.create_object_from_definition(&unrelated, player, Zone::Battlefield);
        assert_eq!(game.current_power(host), Some(2));
        assert!(game.attach_object_to_target(suit, ironsmith::object::AttachmentTarget::Object(host)));
        assert_eq!(game.current_power(host), Some(3), "the Equipment itself contributes one");
        assert!(game.attach_object_to_target(aura, ironsmith::object::AttachmentTarget::Object(host)));
        assert_eq!(game.current_power(host), Some(4), "Aura and Equipment both count; unattached objects do not");
    }
}

#[test]
fn shared_x_definition_scales_only_the_declared_skeleton_subject() {
    use ironsmith::static_abilities::StaticAbilityId;
    use ironsmith::{GameState, PlayerId, Zone};
    let alice = PlayerId(0);
    let bob = PlayerId(1);
    let rows: Vec<serde_json::Value> = serde_json::from_str(include_str!("../../../fixtures/cf8_attached_quoted_grants.json.fixture")).unwrap();
    let row = rows.iter().find(|row| row["name"] == "Skeletal Swarming").unwrap();
    for enchantment in support::definitions_for_text(row["name"].as_str().unwrap(), row["text"].as_str().unwrap()) {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        game.create_object_from_definition(&enchantment, alice, Zone::Battlefield);
        let skeleton = ironsmith_compiler_runtime::compile_to_runtime_definition("Skeleton", "Mana cost: {B}\nType: Creature — Skeleton\nPower/Toughness: 1/1", false).unwrap();
        let first = game.create_object_from_definition(&skeleton, alice, Zone::Battlefield);
        assert_eq!(game.current_power(first), Some(1), "X counts other Skeletons only");
        let enemy = game.create_object_from_definition(&skeleton, bob, Zone::Battlefield);
        assert_eq!(game.current_power(first), Some(1), "opponent's Skeleton is not part of X");
        assert_eq!(game.current_power(enemy), Some(1));
        let second = game.create_object_from_definition(&skeleton, alice, Zone::Battlefield);
        assert_eq!(game.current_power(first), Some(2));
        assert_eq!(game.current_power(second), Some(2));
        assert!(game.calculated_characteristics(first).unwrap().static_abilities.iter().any(|a| a.id() == StaticAbilityId::Trample));
        assert!(!game.calculated_characteristics(enemy).unwrap().static_abilities.iter().any(|a| a.id() == StaticAbilityId::Trample));
    }
}

#[test]
fn source_linked_permission_allows_only_its_exiled_cards_while_source_remains() {
    use ironsmith::ability::AbilityKind;
    use ironsmith::decision::{LegalAction, SelectFirstDecisionMaker, compute_legal_actions};
    use ironsmith::game_loop::resolve_stack_entry_with;
    use ironsmith::game_state::StackEntry;
    use ironsmith::{GameState, PlayerId, Zone};
    let alice = PlayerId(0);
    let rows: Vec<serde_json::Value> = serde_json::from_str(include_str!("../../../fixtures/cf8_attached_quoted_grants.json.fixture")).unwrap();
    let row = rows.iter().find(|row| row["name"] == "Rona, Disciple of Gix").unwrap();
    for definition in support::definitions_for_text(row["name"].as_str().unwrap(), row["text"].as_str().unwrap()) {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        game.turn.active_player = alice;
        game.turn.priority_player = Some(alice);
        game.turn.phase = ironsmith::Phase::FirstMain;
        game.turn.step = None;
        let source = game.create_object_from_definition(&definition, alice, Zone::Battlefield);
        let spell = ironsmith_compiler_runtime::compile_to_runtime_definition("Free Sorcery", "Mana cost: {0}\nType: Sorcery\nDraw a card.", false).unwrap();
        let library = game.create_object_from_definition(&spell, alice, Zone::Library);
        let stable = game.object(library).unwrap().stable_id;
        let unrelated = game.create_object_from_definition(&spell, alice, Zone::Exile);
        let activation = definition.abilities.iter().find_map(|a| match &a.kind {
            AbilityKind::Activated(a) => Some(a), _ => None,
        }).unwrap();
        game.push_to_stack(StackEntry::ability(source, alice, activation.effects.clone()));
        resolve_stack_entry_with(&mut game, &mut SelectFirstDecisionMaker).unwrap().expect_complete();
        let linked = game.find_object_by_stable_id(stable).unwrap();
        assert_eq!(game.object(linked).unwrap().zone, Zone::Exile);
        assert!(game.stack.is_empty(), "exiling the card must not immediately cast it");
        let can_cast = |game: &GameState, id| compute_legal_actions(game, alice).unwrap().iter().any(|a| matches!(a, LegalAction::CastSpell { spell_id, .. } if *spell_id == id));
        assert!(can_cast(&game, linked));
        assert!(!can_cast(&game, unrelated));
        game.move_object_by_game_rule(source, Zone::Graveyard).unwrap();
        assert!(!can_cast(&game, linked));
    }
}

fn full_composition_fixture(name: &str) -> serde_json::Value {
    let rows: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../fixtures/cf8_attached_quoted_grants.json.fixture"
    )).unwrap();
    rows.into_iter().find(|row| row["name"] == name).unwrap()
}

#[test]
fn conditional_attached_stats_keep_both_branches() {
    use ironsmith::{GameState, PlayerId, Zone};
    let player = PlayerId(0);
    let row = full_composition_fixture("Clutch of Undeath");
    for aura in support::definitions_for_text("Clutch of Undeath", row["text"].as_str().unwrap()) {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let human = ironsmith_compiler_runtime::compile_to_runtime_definition("Human", "Type: Creature — Human\nPower/Toughness: 5/5", false).unwrap();
        let zombie = ironsmith_compiler_runtime::compile_to_runtime_definition("Zombie", "Type: Creature — Zombie\nPower/Toughness: 5/5", false).unwrap();
        let human = game.create_object_from_definition(&human, player, Zone::Battlefield);
        let zombie = game.create_object_from_definition(&zombie, player, Zone::Battlefield);
        let aura = game.create_object_from_definition(&aura, player, Zone::Battlefield);
        assert!(game.attach_object_to_target(aura, ironsmith::object::AttachmentTarget::Object(human)));
        assert_eq!(game.current_power(human), Some(2));
        assert_eq!(game.current_toughness(human), Some(2));
        assert!(game.attach_object_to_target(aura, ironsmith::object::AttachmentTarget::Object(zombie)));
        assert_eq!(game.current_power(zombie), Some(8));
        assert_eq!(game.current_toughness(zombie), Some(8));
        assert_eq!(game.current_power(human), Some(5));
    }
}

#[test]
fn a_single_x_definition_stays_with_its_keyword_and_stat_predicates() {
    use ironsmith::{GameState, PlayerId, Zone};
    use ironsmith::static_abilities::StaticAbilityId;
    let player = PlayerId(0);
    let opponent = PlayerId(1);
    let row = full_composition_fixture("Runechanter's Pike");
    for pike in support::definitions_for_text("Runechanter's Pike", row["text"].as_str().unwrap()) {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let bear = ironsmith_compiler_runtime::compile_to_runtime_definition("Bear", "Type: Creature — Bear\nPower/Toughness: 2/2", false).unwrap();
        let instant = ironsmith_compiler_runtime::compile_to_runtime_definition("Instant", "Type: Instant\nDraw a card.", false).unwrap();
        let sorcery = ironsmith_compiler_runtime::compile_to_runtime_definition("Sorcery", "Type: Sorcery\nDraw a card.", false).unwrap();
        let host = game.create_object_from_definition(&bear, player, Zone::Battlefield);
        let pike = game.create_object_from_definition(&pike, player, Zone::Battlefield);
        let first = game.create_object_from_definition(&instant, player, Zone::Graveyard);
        game.create_object_from_definition(&sorcery, player, Zone::Graveyard);
        game.create_object_from_definition(&bear, player, Zone::Graveyard);
        game.create_object_from_definition(&instant, opponent, Zone::Graveyard);
        assert!(game.attach_object_to_target(pike, ironsmith::object::AttachmentTarget::Object(host)));
        assert_eq!(game.current_power(host), Some(4));
        assert_eq!(game.current_toughness(host), Some(2));
        assert!(game.calculated_characteristics(host).unwrap().static_abilities.iter().any(|ability| ability.id() == StaticAbilityId::FirstStrike));
        game.move_object_by_game_rule(first, Zone::Exile).unwrap();
        assert_eq!(game.current_power(host), Some(3));
    }
}

#[test]
fn keyword_sharing_keeps_the_full_graveyard_condition() {
    use ironsmith::{GameState, PlayerId, Zone};
    use ironsmith::static_abilities::StaticAbilityId;
    let player = PlayerId(0);
    let opponent = PlayerId(1);
    let row = full_composition_fixture("Cairn Wanderer");
    for wanderer in support::definitions_for_text("Cairn Wanderer", row["text"].as_str().unwrap()) {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let bird = ironsmith_compiler_runtime::compile_to_runtime_definition("Bird", "Type: Creature — Bird\nPower/Toughness: 2/2\nFlying", false).unwrap();
        let wanderer = game.create_object_from_definition(&wanderer, player, Zone::Battlefield);
        let has_flying = |game: &GameState| game.calculated_characteristics(wanderer).unwrap().static_abilities.iter().any(|ability| ability.id() == StaticAbilityId::Flying);
        game.create_object_from_definition(&bird, player, Zone::Battlefield);
        assert!(!has_flying(&game));
        let graveyard_bird = game.create_object_from_definition(&bird, opponent, Zone::Graveyard);
        assert!(has_flying(&game));
        game.move_object_by_game_rule(graveyard_bird, Zone::Exile).unwrap();
        assert!(!has_flying(&game));
    }
}

#[test]
fn complete_otherwise_attached_statics_follow_host_subtype_and_aura_controller() {
    use ironsmith::{GameState,PlayerId,Zone};
    use ironsmith::object::AttachmentTarget;
    let a=PlayerId(0);let b=PlayerId(1);
    let rows:Vec<serde_json::Value>=serde_json::from_str(include_str!("../../../fixtures/cf8_attached_quoted_grants.json.fixture")).unwrap();
    let row=rows.iter().find(|row|row["name"]=="Burden of Proof").unwrap();
    for definition in support::definitions_for_text(row["name"].as_str().unwrap(),row["text"].as_str().unwrap()) {
        let mut game=GameState::new(vec!["A".into(),"B".into()],20);
        let detective=ironsmith_compiler_runtime::compile_to_runtime_definition("Detective witness","Type: Creature — Detective\nPower/Toughness: 3/4",false).unwrap();
        let human=ironsmith_compiler_runtime::compile_to_runtime_definition("Human witness","Type: Creature — Human\nPower/Toughness: 3/4",false).unwrap();
        let own_detective=game.create_object_from_definition(&detective,a,Zone::Battlefield);
        let own_human=game.create_object_from_definition(&human,a,Zone::Battlefield);
        let foreign_detective=game.create_object_from_definition(&detective,b,Zone::Battlefield);
        let attacking_detective=game.create_object_from_definition(&detective,b,Zone::Battlefield);
        let attacking_human=game.create_object_from_definition(&human,b,Zone::Battlefield);
        let aura=game.create_object_from_definition(&definition,a,Zone::Battlefield);
        assert!(game.attach_object_to_target(aura,AttachmentTarget::Object(own_detective)));
        game.refresh_continuous_state().unwrap();
        assert_eq!((game.current_power(own_detective),game.current_toughness(own_detective)),(Some(5),Some(6)));
        assert!(ironsmith::rules::combat::can_block(game.object(attacking_detective).unwrap(),game.object(own_detective).unwrap(),&game));
        assert!(game.attach_object_to_target(aura,AttachmentTarget::Object(own_human)));
        game.refresh_continuous_state().unwrap();
        assert_eq!((game.current_power(own_detective),game.current_toughness(own_detective)),(Some(3),Some(4)));
        assert_eq!((game.current_power(own_human),game.current_toughness(own_human)),(Some(1),Some(1)));
        assert!(!ironsmith::rules::combat::can_block(game.object(attacking_detective).unwrap(),game.object(own_human).unwrap(),&game));
        assert!(ironsmith::rules::combat::can_block(game.object(attacking_human).unwrap(),game.object(own_human).unwrap(),&game));
        assert!(game.attach_object_to_target(aura,AttachmentTarget::Object(foreign_detective)));
        game.refresh_continuous_state().unwrap();
        assert_eq!((game.current_power(own_human),game.current_toughness(own_human)),(Some(3),Some(4)));
        assert_eq!((game.current_power(foreign_detective),game.current_toughness(foreign_detective)),(Some(1),Some(1)),"a Detective outside the Aura controller's control takes the otherwise branch");
        assert!(!ironsmith::rules::combat::can_block(game.object(own_detective).unwrap(),game.object(foreign_detective).unwrap(),&game));
        game.set_current_controller(aura,b).unwrap();game.refresh_continuous_state().unwrap();
        assert_eq!((game.current_power(foreign_detective),game.current_toughness(foreign_detective)),(Some(5),Some(6)));
        assert!(ironsmith::rules::combat::can_block(game.object(own_detective).unwrap(),game.object(foreign_detective).unwrap(),&game));
        game.move_object_by_game_rule(aura,Zone::Graveyard).unwrap();
        assert_eq!((game.current_power(foreign_detective),game.current_toughness(foreign_detective)),(Some(3),Some(4)));
    }
}
