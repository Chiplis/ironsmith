// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_remove_abilities() {
    let spells=["flying","first strike","trample","vigilance"].map(|keyword|compile("Test",
        &format!("Mana cost: {{1}}\nType: Instant\nTarget creature loses {keyword} until end of turn.")));
    let defs: Vec<_> = (0..20)
        .map(|code| {
            let n = code % 5 + 1;
            let c = creature("Unit", (n, n)).mana_cost(mana(3));
            match code / 5 {
                0 => c.flying(),
                1 => c.first_strike(),
                2 => c.trample(),
                _ => c.vigilance(),
            }
            .build()
        })
        .collect();
    let mut count = 0;
    let mut errors = 0;
    for line in include_str!("debuff.txt").lines() {
        let f: Vec<_> = line
            .split_whitespace()
            .map(|s| s.parse::<i32>().unwrap())
            .collect();
        let mut g = GameState::new(vec!["Seat".into(); f[1] as usize], 20);
        let p = PlayerId::from_index(0);
        g.turn.active_player = PlayerId::from_index(f[2] as u8);
        (g.turn.phase, g.turn.step) = match f[3] {
            0 => (Phase::FirstMain, None),
            1 => (Phase::Combat, Some(Step::DeclareAttackers)),
            2 => (Phase::Combat, Some(Step::DeclareBlockers)),
            _ => (Phase::NextMain, None),
        };
        if g.turn.phase == Phase::Combat {
            g.combat = Some(ironsmith::CombatState::default());
        }
        if f[0] % 5 == 0 {
            g.players[1].life = 7;
        }
        let id = g.create_object_from_definition(&spells[f[4] as usize], p, Zone::Hand);
        let units: Vec<_> = f[7..]
            .iter()
            .enumerate()
            .map(|(i, &n)| {
                g.create_object_from_definition(
                    &defs[n as usize],
                    PlayerId::from_index((i / 3) as u8),
                    Zone::Battlefield,
                )
            })
            .collect();
        let mut m = Memory::new((f[0] + 7) as u64);
        let (score, plan) = spell::cast(
            &g,
            p,
            id,
            g.object(id).unwrap(),
            &ironsmith::CastingMethod::Normal,
            &mut m,
        );
        let pick = match plan.announcement.targets.as_deref() {
            Some([Target::Object(x)]) => units.iter().position(|id| id == x).unwrap() as i32,
            _ if score == 0 => -1,
            _ => -2,
        };
        let next = m.roll(100) as i32;
        if [pick, next] != f[5..7] {
            if errors < 4 {
                eprintln!("{line} {pick} {next}");
            }
            errors += 1;
        }
        count += 1;
    }
    assert_eq!(count, 704);
    assert_eq!(errors, 0);
}
