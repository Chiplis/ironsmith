use ironsmith::cards::builders::CardDefinitionBuilder;
use ironsmith::combat_state::AttackerInfo;
use ironsmith::game_loop::{next_combat_damage_assignment_prompt, try_execute_combat_damage_step};
use ironsmith::{
    Ability, AttackTarget, CardId, CardType, CombatState, GameState, ObjectId, PlayerId,
    PowerToughness, StaticAbility, Target, Zone,
};

fn creature(
    game: &mut GameState,
    controller: PlayerId,
    power: i32,
    abilities: Vec<StaticAbility>,
) -> ObjectId {
    let mut card = CardDefinitionBuilder::new(CardId::new(), "Combatant")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(power, 5));
    for ability in abilities {
        card = card.with_ability(Ability::static_ability(ability));
    }
    game.create_object_from_definition(&card.build(), controller, Zone::Battlefield)
}

#[test]
fn combined_trample_assignments_are_validated_and_rolled_back_as_a_whole() {
    let alice = PlayerId(0);
    let bob = PlayerId(1);
    for deathtouch in [false, true] {
        let mut base = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let lead = creature(&mut base, alice, 3, vec![StaticAbility::trample()]);
        let mut abilities = vec![StaticAbility::trample()];
        if deathtouch {
            abilities.push(StaticAbility::deathtouch());
        }
        let other = creature(&mut base, alice, 5, abilities);
        let blocker = creature(&mut base, bob, 0, vec![]);
        let mut combat = CombatState::default();
        for source in [lead, other] {
            combat.attackers.push(AttackerInfo {
                creature: source,
                target: AttackTarget::Player(bob),
            });
            combat.blockers.insert(source, vec![blocker]);
        }
        base.combat = Some(combat.clone());
        base.refresh_continuous_state().unwrap();
        for marked in [0, 2] {
            for first in 0..=3 {
                for second in 0..=5 {
                    let mut game = base.clone();
                    game.set_damage_marked(blocker, marked);
                    let next = |g: &GameState| {
                        next_combat_damage_assignment_prompt(g, &combat, false, None)
                    };
                    let lethal = marked + first + second >= 5 || deathtouch && second > 0;
                    for (source, power, damage) in [(lead, 3, first), (other, 5, second)] {
                        let prompt = next(&game).unwrap();
                        assert_eq!(source, prompt.source);
                        let choice = [
                            (Target::Object(blocker), damage),
                            (Target::Player(bob), power - damage),
                        ];
                        assert_eq!(
                            prompt.validate(&game, &choice).is_ok(),
                            source == lead || lethal
                        );
                        prompt.record(&mut game, &choice);
                    }
                    let pending = next(&game);
                    assert_eq!(
                        pending.is_none(),
                        lethal,
                        "marked={marked} deathtouch={deathtouch} first={first} second={second}"
                    );
                    if let Some(first_again) = pending {
                        assert_eq!(first_again.source, lead);
                        assert!(game.turn_store.combat_damage_assignments.is_empty());
                        assert_eq!(game.damage_on(blocker), marked);
                        assert_eq!(game.player(bob).unwrap().life, 20);
                    } else {
                        try_execute_combat_damage_step(&mut game, &combat, false).unwrap();
                        assert_eq!(
                            game.player(bob).unwrap().life,
                            20 - (8 - first - second) as i32
                        );
                        assert_eq!(game.damage_on(blocker), marked + first + second);
                    }
                }
            }
        }
    }
}
