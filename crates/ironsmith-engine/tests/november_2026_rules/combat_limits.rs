use ironsmith::cards::builders::CardDefinitionBuilder;
use ironsmith::combat_state::{AttackerInfo, declare_attackers, declare_blockers};
use ironsmith::{
    Ability, AttackTarget, CardId, CardType, CombatState, GameState, ObjectId, PlayerId,
    PowerToughness, StaticAbility, Zone,
};

fn table(shared: bool, limited: bool) -> GameState {
    let seats = (0..4).map(PlayerId).collect::<Vec<_>>();
    let mut game = GameState::new(
        vec!["Alice".into(), "Carol".into(), "Bob".into(), "Dan".into()],
        20,
    );
    if shared {
        game.set_teams(vec![seats[..2].to_vec(), seats[2..].to_vec()])
            .unwrap();
        game.enable_shared_team_turns().unwrap();
    }
    if limited {
        game.enable_limited_range_of_influence(seats, vec![1; 4])
            .unwrap();
    }
    game
}

fn creature(game: &mut GameState, player: u8) -> ObjectId {
    let card = CardDefinitionBuilder::new(CardId::new(), "Combatant")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let id = game.create_object_from_definition(&card, PlayerId(player), Zone::Battlefield);
    game.remove_summoning_sickness(id);
    id
}

fn add_limit(game: &mut GameState, seat: u8, ability: StaticAbility) {
    let card = CardDefinitionBuilder::new(CardId::new(), "Restriction")
        .card_types(vec![CardType::Enchantment])
        .with_ability(Ability::static_ability(ability))
        .build();
    game.create_object_from_definition(&card, PlayerId(seat), Zone::Battlefield);
}
// On a four-seat ring, the only seat outside a range of one is the opposite seat.
fn visible(source: u8, player: u8, limited: bool) -> bool {
    !limited || source.abs_diff(player) != 2
}

fn chosen_creatures(
    creatures: &[(u8, ObjectId); 4],
    mask: u8,
) -> impl Iterator<Item = (u8, ObjectId)> + Clone + '_ {
    creatures
        .iter()
        .enumerate()
        .filter(move |(index, _)| mask & (1 << index) != 0)
        .map(|(_, &creature)| creature)
}

#[test]
fn attacker_caps_count_visible_creatures_across_the_active_team() {
    for limited in [false, true] {
        for source in 0..4 {
            for cap in [1, 2] {
                let mut game = table(true, limited);
                add_limit(
                    &mut game,
                    source,
                    StaticAbility::max_attackers_each_combat(cap),
                );
                let creatures = [0, 0, 1, 1].map(|seat| (seat, creature(&mut game, seat)));
                game.refresh_continuous_state().unwrap();
                for mask in 0..16 {
                    let chosen = chosen_creatures(&creatures, mask);
                    let expected = chosen
                        .clone()
                        .filter(|(seat, _)| visible(source, *seat, limited))
                        .count()
                        <= cap;
                    let attacks = chosen
                        .map(|(seat, id)| (id, AttackTarget::Player(PlayerId(3 - seat))))
                        .collect();
                    let outcome =
                        declare_attackers(&mut game.clone(), &mut CombatState::default(), attacks);
                    assert_eq!(
                        outcome.is_ok(),
                        expected,
                        "range={limited} source={source} cap={cap} mask={mask} {outcome:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn blocker_caps_count_visible_creatures_in_each_declaring_group() {
    for shared in [false, true] {
        for limited in [false, true] {
            for source in 0..4 {
                for cap in [1, 2] {
                    let mut game = table(shared, limited);
                    add_limit(
                        &mut game,
                        source,
                        StaticAbility::max_blockers_each_combat(cap),
                    );
                    let mut combat = CombatState::default();
                    let second_defender = if shared { 2 } else { 1 };
                    let left = creature(&mut game, 0);
                    let right = creature(&mut game, if shared { 1 } else { 0 });
                    combat.attackers = vec![
                        AttackerInfo {
                            creature: left,
                            target: AttackTarget::Player(PlayerId(3)),
                        },
                        AttackerInfo {
                            creature: right,
                            target: AttackTarget::Player(PlayerId(second_defender)),
                        },
                    ];
                    let creatures = [second_defender, second_defender, 3, 3]
                        .map(|seat| (seat, creature(&mut game, seat)));
                    game.combat = Some(combat.clone());
                    game.refresh_continuous_state().unwrap();
                    for mask in 0..16 {
                        let chosen = chosen_creatures(&creatures, mask);
                        let count = |seat: u8| {
                            chosen
                                .clone()
                                .filter(|(p, _)| *p == seat && visible(source, *p, limited))
                                .count()
                        };
                        let expected = if shared {
                            count(second_defender) + count(3) <= cap
                        } else {
                            count(second_defender).max(count(3)) <= cap
                        };
                        let pairs = chosen
                            .map(|(seat, id)| {
                                (id, if seat == second_defender { right } else { left })
                            })
                            .collect();
                        let outcome = declare_blockers(&game, &mut combat.clone(), pairs);
                        assert_eq!(
                            outcome.is_ok(),
                            expected,
                            "shared={shared} range={limited} source={source} cap={cap} mask={mask} {outcome:?}"
                        );
                    }
                }
            }
        }
    }
}
