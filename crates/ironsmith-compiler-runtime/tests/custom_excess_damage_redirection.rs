//! Excess redirection keeps current recipient thresholds and source/recipient scopes.
#[path="custom_final_next_wave_support.rs"] mod source;
use ironsmith::{CardDefinition,Effect,GameState,ObjectId,PlayerId,Zone};
use ironsmith::effects::{DealDamageEffect,EffectContext,execute_effect};
use ironsmith::target::ChooseSpec;
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);const C:PlayerId=PlayerId(2);
const RULE:&str="Excess noncombat damage that would be dealt by sources you control to permanents an opponent controls is dealt to that player instead.";
fn definitions()->[CardDefinition;2]{source::definitions(&serde_json::json!({"name":"Excess redirection control","executable_text":format!("Type: Enchantment\n{RULE}")})).unwrap()}
fn body(name:&str,text:&str)->CardDefinition {ironsmith_compiler_runtime::compile_to_runtime_definition(name,text,false).unwrap()}
fn setup(rule:&CardDefinition)->(GameState,ObjectId,ObjectId){let mut g=GameState::new(vec!["A".into(),"B".into(),"C".into()],20);let rule=g.create_object_from_definition(rule,A,Zone::Battlefield);let damage=g.create_object_from_definition(&body("Damage source","Type: Creature\nPower/Toughness: 3/3"),A,Zone::Battlefield);(g,rule,damage)}
fn hit(g:&mut GameState,source:ObjectId,target:ChooseSpec,amount:i32,combat:bool,unpreventable:bool){let controller=g.current_controller(source).unwrap();execute_effect(g,&Effect::new(DealDamageEffect::new(amount,target).with_combat(combat).with_unpreventable(unpreventable)),&mut EffectContext::new_default(source,controller)).unwrap();}
