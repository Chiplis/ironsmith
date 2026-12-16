// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_flash_creature_timing() {
    let scouts = [
        ("", 2, ""),
        ("", 2, "\nHaste"),
        ("", 2, "\nWhen this creature enters, you gain 2 life."),
        ("Legendary ", 2, ""),
        ("", 0, ""),
    ]
    .map(|(legend, t, etb)| {
        compile(
            "Scout",
            &format!(
                "Mana cost: {{2}}\nType: {legend}Creature\nPower/Toughness: 2/{t}\nFlash{etb}"
            ),
        )
    });
    let attacker = creature("Threat", (3, 3)).haste().build();
    let spare = compile("Forest", "Type: Basic Land — Forest");
    let rows = include_str!("flash.txt").lines().collect::<Vec<_>>();
    assert_eq!(rows.len(), 4400);
    let mut errors = vec![];
    for cases in rows.chunks_exact(55) {
        let key: Vec<_> = cases[0].split_whitespace().collect();
        let profile = match key[0] {
            "Default" => Profile::Default,
            "Cautious" => Profile::Cautious,
            "Reckless" => Profile::Reckless,
            "Experimental" => Profile::Experimental,
            _ => panic!(),
        };
        let def = &scouts[key[1].parse::<usize>().unwrap()];
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        let [p, q, r] = [0, 1, 2].map(PlayerId::from_index);
        let source = g.create_object_from_definition(def, p, Zone::Hand);
        let attack = g.create_object_from_definition(&attacker, q, Zone::Battlefield);
        match key[2] {
            "1" => {
                g.create_object_from_definition(def, p, Zone::Battlefield);
            }
            "2" => g.players[0].life = 3,
            "3" => {
                for _ in 0..7 {
                    g.create_object_from_definition(&spare, p, Zone::Hand);
                }
            }
            _ => (),
        }
        g.turn.turn_number = 7;
        for &line in cases {
            let f: Vec<_> = line.split_whitespace().collect();
            assert_eq!(&f[..3], &key[..3]);
            let phase = f[3].parse::<usize>().unwrap();
            g.turn.active_player = match phase {
                0..=3 => p,
                10 => r,
                _ => q,
            };
            (g.turn.phase, g.turn.step) = match phase {
                0 => (Phase::Beginning, Some(Step::Upkeep)),
                1 | 4 => (Phase::FirstMain, None),
                2 | 8 => (Phase::NextMain, None),
                5 => (Phase::Combat, Some(Step::BeginCombat)),
                6 => (Phase::Combat, Some(Step::DeclareAttackers)),
                7 => (Phase::Combat, Some(Step::DeclareBlockers)),
                _ => (Phase::Ending, Some(Step::End)),
            };
            g.combat = matches!(phase, 6 | 7).then(|| {
                let mut combat = ironsmith::CombatState::default();
                combat.attackers.push(ironsmith::AttackerInfo {
                    creature: attack,
                    target: AttackTarget::Player(p),
                });
                combat
            });
            let mut ai = ForgeController::new(f[4].parse::<u64>().unwrap());
            ai.set_seat(p, profile, &[]);
            let ctx =
                PriorityContext::new(&g, p, vec![cast(source), LegalAction::PassPriority]).unwrap();
            let yes = ai.decide_priority(&g, &ctx) == cast(source);
            if yes != (f[5] == "cast") {
                errors.push(line);
            }
        }
    }
    assert!(
        errors.is_empty(),
        "{} differences, first {:?}",
        errors.len(),
        &errors[..errors.len().min(13)]
    );
}
