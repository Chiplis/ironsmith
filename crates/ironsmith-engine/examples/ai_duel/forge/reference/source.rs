// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::game_state::StackEntry;

#[test]
fn java_prevent_one_source() {
    let shield = compile(
        "Protection",
        "Mana cost: {W}\nType: Instant\nPrevent all damage a source of your choice would deal this turn.",
    );
    let damage = ["", " The damage can't be prevented."].map(|suffix| {
        compile(
            "Probe",
            &format!(
                "Mana cost: {{1}}\nType: Instant\nProbe deals 2 damage to target player.{suffix}"
            ),
        )
    });
    for row in include_str!("source.txt").lines() {
        let mut fields = row.split_whitespace().map(|s| s.parse::<usize>().unwrap());
        let [phase, mask, variant, stack, will_play, index] =
            std::array::from_fn(|_| fields.next().unwrap());
        let (mut g, p, q, mut ai) = setup();
        g.turn.active_player = q;
        g.turn.turn_number = 5;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(if phase == 1 {
            Step::DeclareBlockers
        } else {
            Step::DeclareAttackers
        });
        let mut combat = ironsmith::CombatState::default();
        // The Java fixture calls setBlocked for every attacker in both
        // windows. The phase separately controls the permission to cast.
        combat.block_declaration_complete = true;
        let mut ids = Vec::new();
        for j in 0..3 {
            let a = creature("Probe", (j as i32 + 1, 4 - j as i32)).mana_cost(mana(3));
            let unit = if variant == j {
                a.flying()
            } else if variant == 3 + j {
                a.double_strike()
            } else {
                a
            };
            let id = g.create_object_from_definition(&unit.build(), q, Zone::Battlefield);
            g.remove_summoning_sickness(id);
            combat.attackers.push(ironsmith::AttackerInfo {
                creature: id,
                target: AttackTarget::Player(p),
            });
            let b = g.create_object_from_definition(
                &creature("Guard", (1, 1)).build(),
                p,
                Zone::Battlefield,
            );
            if mask & (1 << j) != 0 {
                combat.blockers.insert(id, vec![b]);
                combat.blocked_attackers.insert(id);
            }
            ids.push(id);
        }
        g.combat = Some(combat);
        for second in [false, true] {
            if (!second && stack < 4) || (second && stack % 4 == 0) {
                continue;
            }
            let id = g.create_object_from_definition(
                &damage[usize::from(second && stack % 4 == 3)],
                q,
                Zone::Stack,
            );
            let mut s = StackEntry::new(id, q);
            s.targets
                .push(Target::Player(if second && stack % 4 == 2 { q } else { p }));
            g.stack.push(s);
            ids.push(id);
        }
        let source = g.create_object_from_definition(&shield, p, Zone::Hand);
        let (score, plan) = spell::cast(
            &g,
            p,
            source,
            g.object(source).unwrap(),
            &ironsmith::CastingMethod::Normal,
            &mut Memory::new(7),
        );
        assert_eq!(score > 0, will_play == 1, "{row} {:?}", plan.primary);
        let c = SelectObjectsContext::new(
            p,
            Some(source),
            "Choose a source",
            ids.iter()
                .map(|&id| SelectableObject::new(id, "Probe"))
                .collect(),
            1,
            Some(1),
        );
        assert_eq!(ai.decide_objects(&g, &c), [ids[index]], "{row}");
    }
}
