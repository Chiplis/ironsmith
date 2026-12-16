// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::effects::{
    ChooseFriendsOrFoesEffect, EffectContext, EffectExecutor, SoulbondPairEffect,
};

#[test]
fn java_partners_and_friends() {
    let mut count = 0;
    let mut errors = 0;
    let defs: Vec<_> = (0..54)
        .map(|n| {
            let size = n % 6 + 1;
            let card = creature("Unit", (size, size)).mana_cost(mana(3));
            match n / 6 {
                1 => card.flying(),
                2 => card.first_strike(),
                3 => card.deathtouch(),
                4 => card.vigilance(),
                5 => card.double_strike(),
                6 => card.trample(),
                7 => card.lifelink(),
                8 => card.defender(),
                _ => card,
            }
            .build()
        })
        .collect();
    let seats = [0, 1, 2, 3].map(PlayerId::from_index);
    for line in include_str!("relations.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let mut g = GameState::new(vec!["Player".to_string(); 4], 20);
        if f[0] == "1" {
            g.enable_team_vs_team(vec![seats[..2].to_vec(), seats[2..].to_vec()])
                .unwrap();
        }
        let p = seats[f[1].parse::<usize>().unwrap()];
        let choices: Vec<_> = f[4..]
            .iter()
            .map(|s| {
                g.create_object_from_definition(
                    &defs[s.parse::<usize>().unwrap()],
                    p,
                    Zone::Battlefield,
                )
            })
            .collect();
        let id = g.create_object_from_definition(&defs[1], p, Zone::Battlefield);
        let mut dm = ForgeController::new(7);
        dm.set_seat(p, Profile::Default, &[]);
        let mut ctx = EffectContext::new(id, p, &mut dm);
        ChooseFriendsOrFoesEffect::new("friends", "foes")
            .execute(&mut g, &mut ctx)
            .unwrap();
        for (i, side) in f[2].chars().enumerate() {
            for (tag, want) in [("friends", '1'), ("foes", '0')] {
                assert_eq!(
                    ctx.get_tagged_players(tag)
                        .is_some_and(|ids| ids.contains(&seats[i])),
                    side == want,
                    "{line}"
                );
            }
        }
        SoulbondPairEffect::new().execute(&mut g, &mut ctx).unwrap();
        let got = choices
            .iter()
            .position(|&x| g.soulbond_partner(id) == Some(x));
        if got != Some(f[3].parse::<usize>().unwrap()) {
            if errors < 4 {
                eprintln!("{line} {got:?}");
            }
            errors += 1;
        }
        count += 1;
    }
    assert_eq!(count, 256);
    assert_eq!(errors, 0);
}
