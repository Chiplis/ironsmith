//! Actual attack-target class and current player life remain independent.
#[path = "custom_final_next_wave_support.rs"] mod source;
use ironsmith::{CardDefinition,GameState,PlayerId,Zone};
use ironsmith::combat_state::{AttackTarget,CombatState};
use ironsmith::decision::{AttackerDeclaration,compute_legal_attackers};
use ironsmith::triggers::TriggerQueue;
const A:PlayerId=PlayerId(0);
const B:PlayerId=PlayerId(1);
const C:PlayerId=PlayerId(2);
fn exercise_targets(definition:&CardDefinition,threshold:i32) {
    let mut game=GameState::new(vec!["A".into(),"B".into(),"C".into()],20);
    let attacker=game.create_object_from_definition(definition,A,Zone::Battlefield);
    exercise_existing_targets(game,attacker,threshold);
}
fn exercise_existing_targets(mut game:GameState,attacker:ironsmith::ObjectId,threshold:i32) {
    game.turn.active_player=A;game.turn.priority_player=Some(A);
    game.turn.phase=ironsmith::Phase::Combat;game.turn.step=Some(ironsmith::Step::DeclareAttackers);
    game.player_mut(C).unwrap().life=1;
    game.remove_summoning_sickness(attacker);
    let walker_definition=ironsmith_compiler_runtime::compile_to_runtime_definition("Attack-target control","Type: Planeswalker\nLoyalty: 3",false).unwrap();
    let walker=game.create_object_from_definition(&walker_definition,B,Zone::Battlefield);
    let battle_definition=ironsmith_compiler_runtime::compile_to_runtime_definition("Battle target control","Type: Battle — Siege\nDefense: 3",false).unwrap();
    let battle=game.create_object_from_definition(&battle_definition,A,Zone::Battlefield);
    assert!(game.set_battle_protector(battle,B));
    for life in [threshold-1,threshold,threshold+1,threshold-1] {
        game.player_mut(B).unwrap().life=life;
        game.refresh_continuous_state().unwrap();
        let legal=compute_legal_attackers(&game,&CombatState::default());
        let option=legal.iter().find(|option|option.creature==attacker).unwrap();
        assert_eq!(option.valid_targets.contains(&AttackTarget::Player(B)),life<threshold);
        assert!(option.valid_targets.contains(&AttackTarget::Player(C)));
        assert!(option.valid_targets.contains(&AttackTarget::Planeswalker(walker)));
        assert!(option.valid_targets.contains(&AttackTarget::Battle(battle)));
        for target in [AttackTarget::Player(B),AttackTarget::Planeswalker(walker),AttackTarget::Battle(battle)] {
            let should_allow=life<threshold || !matches!(&target,AttackTarget::Player(_));
            let mut attempted=game.clone();let mut combat=CombatState::default();
            let result=ironsmith::game_loop::apply_attacker_declarations(&mut attempted,&mut combat,&mut TriggerQueue::new(),&[
                AttackerDeclaration {creature:attacker,target:target.clone()},
            ]);
            assert_eq!(result.is_ok(),should_allow,"life {life}, target {target:?}: {result:?}");
        }
    }
}
