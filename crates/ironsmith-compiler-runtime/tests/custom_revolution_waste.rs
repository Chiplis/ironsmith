//! Complete Revolution Waste characteristic replacement through generic object templates.
//! Activate-cost and action-receipt readers are separate from this body operation.
use ironsmith::{GameState, ObjectId, PlayerId, Zone};
use ironsmith::ability::AbilityKind;
use ironsmith::decision::{DecisionMaker, SelectFirstDecisionMaker};
use ironsmith::decisions::context::{BooleanContext, SelectObjectsContext};
use ironsmith::effects::{EffectContext, ResolvedTarget, execute_effect};
use ironsmith::object::CounterType;
use ironsmith::types::{CardType, Subtype, Supertype};
use ironsmith_compiled_artifact::CompiledCardArtifact;
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
const TEMPLATE: &str = "a basic land named Wastes with \"{T}: Add {C}\" and loses all other supertypes, card types, subtypes, and abilities";
fn definitions(name: &str, text: &str) -> [ironsmith::cards::CardDefinition; 2] {
    let builder = ironsmith_compiler::CardDefinitionBuilder::new(ironsmith_compiler::ids::CardId::new(),name).with_custom_keyword("Waste");
    let (result, loss) = ironsmith_compiler::parse_loss::capture(|| ironsmith_compiler::word_claims::with_enforcement_options(true,true,|| ironsmith_compiler_runtime::compile_builder_to_artifact(builder,text,false)));
    assert!(!loss.is_lossy(),"{name}: {}",loss.reasons_text());
    let (artifact,direct)=result.unwrap_or_else(|e|panic!("{name}: {text}\n{e:?}"));
    let decoded=CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();
    assert_eq!(decoded,artifact);
    [direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&decoded).unwrap()]
}
/// Reference objects never author Waste, so they carry no Waste identity.
fn card(name:&str,text:&str)->ironsmith::cards::CardDefinition {
    let builder=ironsmith_compiler::CardDefinitionBuilder::new(ironsmith_compiler::ids::CardId::new(),name);
    ironsmith_compiler_runtime::compile_builder_to_artifact(builder,text,false).unwrap_or_else(|e|panic!("{name}: {text}\n{e:?}")).1
}
fn assert_wastes(game:&GameState,id:ObjectId) {
    let view=game.current_characteristics(id).unwrap();
    assert_eq!(view.name.as_ref(),"Wastes");
    assert_eq!(view.card_types.as_slice(),&[CardType::Land]);
    assert_eq!(view.supertypes.as_slice(),&[Supertype::Basic]);
    assert!(view.subtypes.is_empty(),"all former subtype families must be erased: {:?}",view.subtypes);
    let abilities=game.current_abilities(id).unwrap();
    assert_eq!(abilities.len(),1,"old printed/granted abilities must be erased");
    assert!(abilities[0].is_mana_ability());
}
struct Choice { accept:bool, land:Option<ObjectId> }
impl DecisionMaker for Choice {
    fn decide_boolean(&mut self,_:&GameState,_:&BooleanContext)->bool {self.accept}
    fn decide_objects(&mut self,game:&GameState,ctx:&SelectObjectsContext)->Vec<ObjectId> {
        if let Some(land)=self.land { if ctx.candidates.iter().any(|c|c.id==land && c.legal) {return vec![land];} }
        SelectFirstDecisionMaker.decide_objects(game,ctx)
    }
}
