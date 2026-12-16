// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_reserve_for_second_main() {
    let blades = (1..=3).map(|n| compile(
        "Blade",
        &format!("Mana cost: {{1}}\nType: Artifact — Equipment\nEquipped creature gets +1/+1.\nEquip {{{n}}}"),
    )).collect::<Vec<_>>();
    let forest = compile("Forest", "Type: Basic Land — Forest");
    let threats = (1..=6)
        .map(|n| {
            let t = creature(&format!("Threat{n}"), (n, n)).mana_cost(mana(n as _));
            if n == 3 { t.haste() } else { t }.build()
        })
        .collect::<Vec<_>>();
    let mut observed = 0;
    let mut diff = vec![];
    for row in include_str!("reserve.txt").lines() {
        observed += 1;
        let f = row.split_whitespace().collect::<Vec<_>>();
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let (mut g, p, _, _) = setup();
        g.turn.turn_number = 7;
        let blade = g.create_object_from_definition(&blades[n(8) - 1], p, Zone::Battlefield);
        let old = g.create_object_from_definition(&threats[0], p, Zone::Battlefield);
        let next = g.create_object_from_definition(&threats[n(1) - 1], p, Zone::Battlefield);
        g.remove_summoning_sickness(old);
        g.remove_summoning_sickness(next);
        assert!(g.attach_object_to_target(blade, ironsmith::object::AttachmentTarget::Object(old)));
        let lands = (0..n(2))
            .map(|_| g.create_object_from_definition(&forest, p, Zone::Battlefield))
            .collect::<Vec<_>>();
        for unit in f[3].bytes().filter(|&c| c != b'-') {
            g.create_object_from_definition(&threats[(unit - b'1') as usize], p, Zone::Hand);
        }
        let ability_index = g
            .object(blade)
            .unwrap()
            .abilities
            .iter()
            .position(|a| matches!(a.kind, AbilityKind::Activated(_)))
            .unwrap();
        let action = LegalAction::ActivateAbility {
            source: blade,
            ability_index,
        };
        let mut memory = Memory::new(7);
        memory.profile = java_profile(f[0]);
        let check = |g: &GameState, m: &mut Memory| {
            let c = PriorityContext::new(g, p, vec![action.clone(), LegalAction::PassPriority])
                .unwrap();
            priority(g, &c, || 20, m, &[]) == Some(action.clone())
        };
        let AbilityKind::Activated(act) = &g.object(blade).unwrap().abilities[ability_index].kind
        else {
            unreachable!()
        };
        let want =
            equipment::preference(&g, p, blade, act, &mut Plan::default(), &mut memory.clone())
                .unwrap()
                > 0;
        let early = check(&g, &mut memory);
        assert!(memory.held.iter().all(|id| lands.contains(id)), "{row}");
        let reserved = memory.held.len();
        // Check affordability again after the window changes without
        // applying the tentative equipment move from the first window.
        memory.activations.clear();
        memory.intent = None;
        g.turn.phase = Phase::NextMain;
        let late = check(&g, &mut memory);
        assert!(memory.held.is_empty());
        if [reserved, want as usize, early as usize, late as usize] != [n(4), n(5), n(6), n(7)] {
            diff.push(format!("{row} got {reserved} {want} {early} {late}"));
        }
    }
    assert_eq!(observed, 1980);
    assert!(
        diff.is_empty(),
        "{} {:?}",
        diff.len(),
        &diff[..diff.len().min(10)]
    );
}
