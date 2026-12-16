// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_equipment_targets_and_moves() {
    let blade = compile(
        "Blade",
        "Mana cost: {1}\nType: Artifact — Equipment\nEquipped creature gets +1/+1.\nEquip {1}",
    );
    let land = compile("Forest", "Type: Basic Land — Forest");
    let threat = |n: i32| {
        let c = creature(&format!("Threat{n}"), (n, n)).mana_cost(mana(n as _));
        if n == 3 { c.haste() } else { c }.build()
    };
    let mut errors = vec![];
    let mut count = 0;
    let rows = include_str!("equip.txt").lines().collect::<Vec<_>>();
    for board in rows.chunks_exact(14) {
        let key: Vec<_> = board[0].split_whitespace().collect();
        let profile = match key[0] {
            "Default" => Profile::Default,
            "Cautious" => Profile::Cautious,
            "Reckless" => Profile::Reckless,
            "Experimental" => Profile::Experimental,
            _ => unreachable!(),
        };
        let a = key[1].parse::<i32>().unwrap();
        let b = key[2].parse::<i32>().unwrap();
        let first = threat(a);
        let second = threat(b);
        let peer = creature("Peer", (b, b)).mana_cost(mana(a as _)).build();
        for &line in board {
            let f: Vec<_> = line.split_whitespace().collect();
            assert_eq!(&f[..3], &key[..3]);
            let (mut g, p, _, _) = setup();
            g.turn.phase = if f[4] == "1" {
                Phase::FirstMain
            } else {
                Phase::NextMain
            };
            let source = g.create_object_from_definition(&blade, p, Zone::Battlefield);
            let x = g.create_object_from_definition(&first, p, Zone::Battlefield);
            let y = g.create_object_from_definition(
                if f[3] == "4" { &peer } else { &second },
                p,
                Zone::Battlefield,
            );
            g.create_object_from_definition(&land, p, Zone::Battlefield);
            g.remove_summoning_sickness(x);
            g.remove_summoning_sickness(y);
            match f[3] {
                "1" => {
                    g.tap(x);
                }
                "2" => {
                    g.set_summoning_sick(y);
                }
                "3" | "4" => assert!(g.attach_object_to_target(
                    source,
                    ironsmith::object::AttachmentTarget::Object(x)
                )),
                _ => (),
            };
            assert_eq!(g.calculated_power(x), Some(f[6].parse().unwrap()), "{line}");
            let o = g.object(source).unwrap();
            let ability_index = o
                .abilities
                .iter()
                .position(|a| matches!(&a.kind, AbilityKind::Activated(_)))
                .unwrap();
            let action = LegalAction::ActivateAbility {
                source,
                ability_index,
            };
            let mut memory = Memory::new(7);
            memory.profile = profile;
            if f[5] == "1" {
                memory
                    .activations
                    .push((o.stable_id.object_id(), ability_index));
            }
            let ctx = PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority])
                .unwrap();
            let actual = if priority(&g, &ctx, || 20, &mut memory, &[]) == Some(action) {
                let prompt = TargetsContext::new(
                    p,
                    source,
                    "",
                    vec![TargetRequirementContext::single(
                        "",
                        vec![Target::Object(y), Target::Object(x)],
                    )],
                );
                match targets(&g, &prompt, &mut memory).unwrap().as_slice() {
                    [Target::Object(t)] if *t == x => "A",
                    [Target::Object(t)] if *t == y => "B",
                    _ => panic!("{line}"),
                }
            } else {
                "-"
            };
            if f[7] != actual {
                errors.push((line, actual));
            }
            count += 1;
        }
    }
    assert_eq!(count, 1680);
    assert!(
        errors.is_empty(),
        "{} differences, first {:?}",
        errors.len(),
        &errors[..errors.len().min(9)]
    );
}
