//! Unregistered Inscribe candidate: ordinary hand activation, exact exile link,
//! and noncopiable gained attack trigger. Parent validates before certification.
use ironsmith::{CardDefinition, Effect, GameState, ObjectId, PlayerId, Zone};
use ironsmith::decision::{DecisionMaker, LegalAction, SelectFirstDecisionMaker, compute_legal_actions};
use ironsmith::effects::{EffectContext, execute_effect};
use ironsmith_compiled_artifact::CompiledCardArtifact;
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
fn definitions() -> [CardDefinition; 2] {
    let fixture: serde_json::Value = serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-inscribe.json")).unwrap();
    let reminder = fixture["mechanics"][0]["executable_reminder"].as_str().unwrap().replace("{Cost}", "{U}");
    let text = format!("Mana cost: {{U}}\nType: Sorcery\nYou gain 1 life.\n{reminder}");
    let builder = ironsmith_compiler::CardDefinitionBuilder::new(ironsmith_compiler::ids::CardId::new(), "Hand inscription witness").with_custom_keyword("Inscribe");
    let (result, loss) = ironsmith_compiler::parse_loss::capture(|| ironsmith_compiler::word_claims::with_enforcement_options(true, true, || ironsmith_compiler_runtime::compile_builder_to_artifact(builder, &text, false)));
    assert!(!loss.is_lossy(), "{}", loss.reasons_text());
    let (artifact, direct) = result.unwrap();
    let decoded = CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();
    assert_eq!(artifact, decoded);
    [direct, ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&decoded).unwrap()]
}
struct Choices {host: ObjectId, cast: bool, public_views: usize}
impl DecisionMaker for Choices {
    fn decide_boolean(&mut self, _: &GameState, _: &ironsmith::decisions::context::BooleanContext) -> bool {self.cast}
    fn decide_objects(&mut self, game: &GameState, ctx: &ironsmith::decisions::context::SelectObjectsContext) -> Vec<ObjectId> {
        if ctx.candidates.iter().any(|candidate| candidate.id == self.host && candidate.legal) {vec![self.host]} else {SelectFirstDecisionMaker.decide_objects(game, ctx)}
    }
    fn view_cards(&mut self, _: &GameState, _: PlayerId, _: &[ObjectId], ctx: &ironsmith::decisions::context::ViewCardsContext) {if ctx.public {self.public_views += 1;}}
}
fn activate(game: &mut GameState, source: ObjectId, dm: &mut Choices) {
    use ironsmith::game_loop::{PriorityLoopState, PriorityResponse, apply_priority_response_with_dm, apply_decision_context_with_dm};
    let action = compute_legal_actions(game, A).unwrap().into_iter().find(|action| matches!(action, LegalAction::ActivateAbility {source: id, ..} if *id == source)).expect("hand activation is offered");
    let mut queue = ironsmith::triggers::TriggerQueue::new();
    let mut state = PriorityLoopState::new(2);
    let mut progress = apply_priority_response_with_dm(game, &mut queue, &mut state, &PriorityResponse::PriorityAction(action), dm).unwrap();
    for _ in 0..64 {
        if !state.has_pending_action() {return;}
        let ironsmith::GameProgress::NeedsDecisionCtx(ctx) = progress else {panic!("{progress:?}")};
        progress = apply_decision_context_with_dm(game, &mut queue, &mut state, &ctx, dm).unwrap();
    }
    panic!("activation did not finish");
}
fn attack(game: &mut GameState, host: ObjectId, dm: &mut Choices) {
    let defender = if game.controller_of(game.object(host).unwrap()) == A {B} else {A};
    let event = ironsmith::triggers::TriggerEvent::new(ironsmith::events::CreatureAttackedEvent::new(host, ironsmith::events::AttackEventTarget::Player(defender)), Default::default());
    game.queue_trigger_event(Default::default(), event);
    let mut queue = ironsmith::triggers::TriggerQueue::new();
    ironsmith::game_loop::drain_pending_trigger_events_with_dm(game, &mut queue, dm).unwrap();
    ironsmith::game_loop::put_triggers_on_stack_with_dm(game, &mut queue, dm).unwrap();
}
fn move_to(game: &mut GameState, source: ObjectId, zone: Zone) -> ObjectId {
    let stable = game.object(source).unwrap().stable_id;
    execute_effect(game, &Effect::new(ironsmith::effects::MoveToZoneEffect::new(ironsmith::target::ChooseSpec::SpecificObject(source), zone, false)), &mut EffectContext::new_default(source, A)).unwrap();
    game.find_object_by_stable_id(stable).unwrap()
}
fn pending_activation(definition: &CardDefinition, host_owner: PlayerId) -> (GameState, ObjectId, ObjectId, Choices) {
    let mut game=GameState::new(vec!["A".into(),"B".into()],20);
    game.turn.active_player=A;game.turn.priority_player=Some(A);game.turn.phase=ironsmith::game_state::Phase::FirstMain;game.turn.step=None;
    let body=ironsmith_compiler_runtime::compile_to_runtime_definition("Eligible host","Type: Creature\nPower/Toughness: 2/2",false).unwrap();
    let host=game.create_object_from_definition(&body,A,Zone::Battlefield);
    let source=game.create_object_from_definition(definition,A,Zone::Hand);
    game.player_mut(A).unwrap().mana_pool.add(ironsmith::mana::ManaSymbol::Blue,1);
    let mut dm=Choices{host,cast:false,public_views:0};activate(&mut game,source,&mut dm);
    game.set_current_controller(host,host_owner).unwrap();
    (game,source,host,dm)
}
