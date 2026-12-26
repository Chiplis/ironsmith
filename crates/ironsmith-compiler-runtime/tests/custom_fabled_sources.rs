//! Full authored Fabled front/back compilation and native transformed Aura attachment.
use ironsmith::{CardDefinition,GameState,ObjectId,PlayerId,Zone};
use ironsmith::decision::{LegalAction,SelectFirstDecisionMaker,compute_legal_actions};
use ironsmith_compiled_artifact::{CompiledCardArtifact, ArtifactCardId, ArtifactCardIdentity, CompiledCardPayload, wire_definition_from_serializable};
const A:PlayerId=PlayerId(0);
fn compile(builder: ironsmith_compiler::CardDefinitionBuilder, text: String, payment: Option<&str>) -> (CompiledCardArtifact, CardDefinition) {
        let (result, loss) = ironsmith_compiler::parse_loss::capture(|| ironsmith_compiler::word_claims::with_enforcement_options(true, true, || {
            ironsmith_compiler::CompilerFacade::new().compile_definition(builder, text.clone(), ironsmith_compiler::CompilePolicy {allow_unsupported: false})
        }));
        assert!(!loss.is_lossy(), "{}", loss.reasons_text());
        let mut compiled = result.unwrap();
        // Match browser/audit ordering: attribute on the compiler definition,
        // before wire serialization or runtime materialization.
        if let Some(keyword) = payment {
            assert!(compiled.definition.attribute_custom_keyword_payment(keyword), "one uniquely attributable generic price is required");
        }
        let wire = wire_definition_from_serializable(&compiled.definition).unwrap();
        let wire = ironsmith_text::with_choice_decision_labels(wire, |effect| ironsmith_runtime_catalog::artifact_materializer::materialize_effect(effect).map_err(|error| error.to_string())).unwrap();
        let direct = ironsmith_compiler_runtime::into_runtime_definition(compiled.definition.clone()).unwrap();
        if let Some(keyword) = payment {assert_eq!(direct.alternative_casts[0].name(), keyword);}
        let artifact = CompiledCardArtifact::new(ArtifactCardIdentity {
            local_id: ArtifactCardId(compiled.definition.card.id.0), name: compiled.definition.card.name.clone(), face_name: None,
            other_face: compiled.definition.card.other_face.map(|id| ArtifactCardId(id.0)),
            linked_face_layout: Some("transform_like".into()),
        }, CompiledCardPayload {definition: wire, canonical_text: ironsmith_text::compiled_text_lines(&direct).join("\n"), ability_labels: ironsmith_text::ability_surface_texts(&direct)},
        "front-spell-entry-test", text.as_bytes());
        (artifact, direct)
    }

fn source_pairs(name:&str)->[(CardDefinition,CardDefinition);2]{
 let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-fabled-source-complete.json")).unwrap();
 let card=fixture["mechanics"].as_array().unwrap().iter().flat_map(|row|row["representative_cards"].as_array().unwrap()).find(|card|card["name"]==name).unwrap();
 let faces=card["executable_faces"].as_array().unwrap();assert_eq!(faces.len(),2);
 let front_id=ironsmith_compiler::ids::CardId::new();let back_id=ironsmith_compiler::ids::CardId::new();
 let front=ironsmith_compiler::CardDefinitionBuilder::new(front_id,faces[0]["name"].as_str().unwrap()).other_face(back_id).other_face_name(faces[1]["name"].as_str().unwrap()).linked_face_layout(ironsmith_compiler::card::LinkedFaceLayout::TransformLike).transforming_dfc(true).with_custom_keyword("Fabled");
 let back=ironsmith_compiler::CardDefinitionBuilder::new(back_id,faces[1]["name"].as_str().unwrap()).other_face(front_id).other_face_name(faces[0]["name"].as_str().unwrap()).linked_face_layout(ironsmith_compiler::card::LinkedFaceLayout::TransformLike).transforming_dfc(true);
 let colors=|face:&serde_json::Value|{let mut colors=ironsmith::color::ColorSet::COLORLESS;for color in face["color_indicator"].as_array().unwrap(){colors=colors.union(match color.as_str().unwrap(){"White"=>ironsmith::color::ColorSet::WHITE,"Blue"=>ironsmith::color::ColorSet::BLUE,"Black"=>ironsmith::color::ColorSet::BLACK,"Red"=>ironsmith::color::ColorSet::RED,"Green"=>ironsmith::color::ColorSet::GREEN,_=>panic!("unrecognized source color")});}colors};
 let front=front.color_indicator(colors(&faces[0]));let back=back.color_indicator(colors(&faces[1]));
 let(fa,f)=compile(front,faces[0]["executable_text"].as_str().unwrap().into(),Some("Fabled"));let(ba,b)=compile(back,faces[1]["executable_text"].as_str().unwrap().into(),None);
 assert!(f.alternative_casts[0].battlefield_instructions().attach_to_resolving_spell_target);
 let restore=|artifact:CompiledCardArtifact|{let decoded=CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();assert_eq!(decoded,artifact);ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&decoded).unwrap()};
 [(f,b),(restore(fa),restore(ba))]
}
fn announce(game: &mut GameState, action: LegalAction) {
    use ironsmith::game_loop::{PriorityLoopState, PriorityResponse, apply_priority_response_with_dm, apply_decision_context_with_dm};
    let mut state = PriorityLoopState::new(2);
    let mut queue = ironsmith::triggers::TriggerQueue::new();
    let mut dm = SelectFirstDecisionMaker;
    let mut progress = apply_priority_response_with_dm(game, &mut queue, &mut state, &PriorityResponse::PriorityAction(action), &mut dm).unwrap();
    for _ in 0..64 {
        if !state.has_pending_action() { break; }
        let ironsmith::GameProgress::NeedsDecisionCtx(ctx) = progress else {panic!("{progress:?}")};
        progress = apply_decision_context_with_dm(game, &mut queue, &mut state, &ctx, &mut dm).unwrap();
    }
    assert!(!state.has_pending_action());
}
fn setup(front: &CardDefinition, back: &CardDefinition, zone: Zone) -> (GameState, ObjectId) {
    let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
    game.register_linked_face_definition(front); game.register_linked_face_definition(back);
    game.turn.active_player = A; game.turn.priority_player = Some(A);
    game.turn.phase = ironsmith::game_state::Phase::FirstMain; game.turn.step = None;
    let source = game.create_object_from_definition(front, A, zone);
    (game, source)
}

fn cast_selected(game:&mut GameState,source:ObjectId,selected:bool){
 for color in [ironsmith::mana::ManaSymbol::White,ironsmith::mana::ManaSymbol::Blue,ironsmith::mana::ManaSymbol::Black,ironsmith::mana::ManaSymbol::Red,ironsmith::mana::ManaSymbol::Green,ironsmith::mana::ManaSymbol::Colorless]{game.player_mut(A).unwrap().mana_pool.add(color,10);}
 let action=compute_legal_actions(game,A).unwrap().into_iter().find(|action|matches!(action,LegalAction::CastSpell{spell_id,casting_method,..} if *spell_id==source && matches!(casting_method,ironsmith::alternative_cast::CastingMethod::Alternative(_))==selected)).expect("authored front remains castable with native targets");announce(game,action);
}
