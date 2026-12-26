use ironsmith::{CardType, GameState, PlayerId, Zone};
use ironsmith::ability::AbilityKind;
use ironsmith::decision::SelectFirstDecisionMaker;
use ironsmith::mana::ManaSymbol;
use ironsmith::special_actions::{SpecialAction, can_perform_check, perform};
#[path = "custom_final_next_wave_support.rs"] mod source_support;
const A: PlayerId = PlayerId::from_index(0);
fn definitions(name: &str, text: &str) -> [ironsmith::cards::CardDefinition; 2] {
    source_support::definitions(&serde_json::json!({"name":name,"executable_text":text}))
        .unwrap_or_else(|error|panic!("{name}: {error}"))
}
fn source_definitions(source: &serde_json::Value) -> [ironsmith::cards::CardDefinition; 2] {
    source_support::definitions(source).unwrap_or_else(|error|panic!("{}: {error}",source["name"]))
}

fn action(game: &GameState, source: ironsmith::ObjectId) -> SpecialAction {
    let index = game.current_characteristics(source).unwrap().abilities.iter().position(|ability| matches!(&ability.kind,
        AbilityKind::Static(rule) if matches!(rule.compiled_model().map(|model| &model.payload),
            Some(ironsmith_core::StaticAbilityPayload::IntrinsicImmediateAction { .. })))).unwrap();
    SpecialAction::PerformIntrinsicAction { source_id: source, ability_index: index }
}
#[test]
fn supplied_source_vocabulary_is_transported_on_both_routes_and_stays_local() {
    let source=serde_json::json!({"name":"Local source vocabulary probe",
        "executable_text":"Type: Creature — PrivatePerformer\nPower/Toughness: 1/1",
        "custom_subtypes":[{"singular":"PrivatePerformer","plural":"PrivatePerformers","family":"Creature"}]});
    for definition in source_definitions(&source) { assert_eq!(definition.card.subtypes.len(),1); }
    let mut undeclared=source;undeclared.as_object_mut().unwrap().remove("custom_subtypes");
    // The prior source's explicit vocabulary is not process-global. Its own
    // type line still declares the word for that card alone (CR 205.3).
    assert!(ironsmith_core::custom_subtypes::lookup("PrivatePerformer").is_none(),"a previous source's vocabulary must not become process-global admission");
    let _ = source_support::definitions(&undeclared);
    assert!(ironsmith_core::custom_subtypes::lookup("PrivatePerformer").is_none(),"an implicit type-line declaration must stay local to its compilation");
}

#[test]
fn imperative_player_loop_keeps_optional_caster_separate_from_graveyard_owner() {
    fn find_cast<'a>(effects:&'a [ironsmith::Effect])->Option<&'a ironsmith::effects::MayCastMatchingSpellWithoutPayingManaCostEffect> {
        for effect in effects {
            if let Some(cast)=effect.downcast_ref::<ironsmith::effects::MayCastMatchingSpellWithoutPayingManaCostEffect>() { return Some(cast); }
            if let Some(optional)=effect.downcast_ref::<ironsmith::effects::MayEffect>() {
                if let Some(cast)=find_cast(&optional.effects) { return Some(cast); }
            }
        }
        None
    }
    let body="Type: Sorcery\nFor each player, you may cast an instant or sorcery card from that player's graveyard without paying its mana cost.";
    for definition in definitions("Participant-key casting probe",body) {
        let program=definition.spell_effect.as_ref().unwrap();
        let effects=program.all_effects();
        let loop_effect=effects.iter().find_map(|effect|effect.downcast_ref::<ironsmith::effects::ForPlayersEffect>()).unwrap();
        assert_eq!(loop_effect.filter,ironsmith::target::PlayerFilter::Any);
        assert!(loop_effect.sequential);
        let cast=find_cast(&loop_effect.effects).unwrap();
        assert_eq!(cast.player,ironsmith::target::PlayerFilter::You);
        assert_eq!(cast.zone_owner,ironsmith::target::PlayerFilter::IteratedPlayer);
        assert_eq!(cast.zone,Zone::Graveyard);
    }
}
