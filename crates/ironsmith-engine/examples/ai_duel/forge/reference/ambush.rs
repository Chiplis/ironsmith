// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_flash_combat_timing() {
    let triggers = [
        (
            "True",
            "When this creature enters, untap all creatures you control.",
        ),
        (
            "True",
            "When this creature enters, untap another target creature you control.",
        ),
        (
            "True",
            "When this creature enters, target creature gains first strike until end of turn.",
        ),
        (
            "True",
            "When this creature enters, target creature gets +0/+3 until end of turn.",
        ),
        (
            "True",
            "When this creature enters, remove target attacking or blocking creature from combat.",
        ),
        (
            "True",
            "When this creature enters, prevent all combat damage that would be dealt this turn.",
        ),
        (
            "BlockOnly",
            "When this creature enters, exile all attacking creatures.",
        ),
        (
            "BlockOnly",
            "Whenever a creature deals combat damage to you, if this creature entered this turn, exile that creature until this creature leaves the battlefield.",
        ),
    ];
    let mut errors = 0;
    let mut count = 0;
    for (kind, text) in triggers {
        let def = compile(
            "Scout",
            &format!("Mana cost: {{2}}\nType: Creature\nPower/Toughness: 2/2\nFlash\n{text}"),
        );
        let (mut g, p, q, _) = setup_profile(Profile::Default);
        let id = g.create_object_from_definition(&def, p, Zone::Hand);
        let unit = g.create_object_from_definition(
            &creature("Unit", (2, 2)).build(),
            p,
            Zone::Battlefield,
        );
        let enemy = g.create_object_from_definition(
            &creature("Enemy", (3, 3)).build(),
            q,
            Zone::Battlefield,
        );
        g.remove_summoning_sickness(unit);
        g.remove_summoning_sickness(enemy);
        for line in include_str!("ambush.txt").lines() {
            let f: Vec<_> = line.split_whitespace().collect();
            if kind != f[1] {
                continue;
            }
            let own = f[2] == "0";
            g.turn.active_player = if own { p } else { q };
            (g.turn.phase, g.turn.step) = match f[3] {
                "0" => (Phase::Beginning, Some(Step::Upkeep)),
                "1" => (Phase::FirstMain, None),
                "2" => (Phase::Combat, Some(Step::BeginCombat)),
                "3" => (Phase::Combat, Some(Step::DeclareAttackers)),
                "4" => (Phase::Combat, Some(Step::DeclareBlockers)),
                "5" => (Phase::NextMain, None),
                _ => (Phase::Ending, Some(Step::End)),
            };
            g.players[0].life = f[4].parse().unwrap();
            g.combat = (g.turn.phase == Phase::Combat).then(|| {
                let mut c = ironsmith::CombatState::default();
                if f[3] != "2" {
                    c.attackers.push(ironsmith::AttackerInfo {
                        creature: if own { unit } else { enemy },
                        target: AttackTarget::Player(if own { q } else { p }),
                    });
                }
                c
            });
            let mut m = Memory::new(7);
            m.profile = java_profile(f[0]);
            let (score, _) = spell::cast(
                &g,
                p,
                id,
                g.object(id).unwrap(),
                &ironsmith::CastingMethod::Normal,
                &mut m,
            );
            let actual = (score > 0, m.roll(100));
            if actual != (f[5] == "1", f[6].parse().unwrap()) {
                if errors < 6 {
                    eprintln!("{text} {line} {actual:?}");
                }
                errors += 1;
            }
            count += 1;
        }
    }
    assert_eq!(count, triggers.len() * 112);
    assert_eq!(errors, 0);
}
