// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_move_disabling_aura() {
    let binding = compile(
        "Binding",
        "Mana cost: {2}{W}\nType: Enchantment — Aura\nEnchant creature\nEnchanted creature can't attack or block.\nSacrifice another permanent: Attach Binding to target creature. Activate only as a sorcery and only once each turn.",
    );
    let forest = compile("Forest", "Type: Basic Land — Forest");
    let unit = |size: i32| creature("Probe", (size, size)).mana_cost(mana(3));
    let mut errors = [0; 3];
    let mut count = 0;
    for line in include_str!("curse.txt").lines() {
        count += 1;
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<i32>().unwrap();
        let (mut g, p, q, _) = setup();
        let mut m = Memory::new(7);
        m.profile = java_profile(f[0]);
        g.turn.turn_number = 7;
        g.turn.phase = if n(4) == 1 {
            Phase::FirstMain
        } else {
            Phase::NextMain
        };
        g.turn.active_player = p;
        g.turn.step = None;
        let mut payments =
            vec![g.create_object_from_definition(&unit(1).build(), p, Zone::Battlefield)];
        if n(5) & 1 != 0 {
            payments.push(g.create_object_from_definition(&forest, p, Zone::Battlefield));
        }
        if n(5) & 2 != 0 {
            let small = creature("Cheap", (2, 2)).mana_cost(mana(2)).build();
            payments.push(g.create_object_from_definition(&small, p, Zone::Battlefield));
        }
        let source = g.create_object_from_definition(&binding, p, Zone::Battlefield);
        let x = g.create_object_from_definition(&unit(n(1)).build(), q, Zone::Battlefield);
        let candidate = unit(n(2));
        let def = match n(3) {
            1 => candidate.flying(),
            2 => candidate.defender(),
            _ => candidate,
        }
        .build();
        let y = g.create_object_from_definition(&def, q, Zone::Battlefield);
        g.remove_summoning_sickness(x);
        g.remove_summoning_sickness(y);
        assert!(g.attach_object_to_target(source, ironsmith::object::AttachmentTarget::Object(x)));
        let index = g
            .object(source)
            .unwrap()
            .abilities
            .iter()
            .position(|a| matches!(&a.kind, AbilityKind::Activated(_)))
            .unwrap();
        let action = LegalAction::ActivateAbility {
            source,
            ability_index: index,
        };
        let menu =
            PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
        let expected = usize::try_from(n(6)).ok().map(|index| payments[index]);
        let choice = tribute::reattach_payment(&g, &m, &payments);
        let cast = priority(&g, &menu, || 20, &mut m, &[]) == Some(action);
        let mut selected = "-";
        if cast {
            let ctx = TargetsContext::new(
                p,
                source,
                "",
                vec![TargetRequirementContext::single(
                    "",
                    vec![Target::Object(x), Target::Object(y)],
                )],
            );
            selected = match targets(&g, &ctx, &mut m).as_deref() {
                Some([Target::Object(id)]) if *id == y => "new",
                Some([Target::Object(id)]) if *id == x => "old",
                _ => "other",
            };
            let pay = SelectObjectsContext::new(
                p,
                Some(source),
                "Sacrifice another permanent",
                payments
                    .iter()
                    .rev()
                    .map(|&id| SelectableObject::new(id, "Permanent"))
                    .collect(),
                1,
                Some(1),
            );
            if let Some(chosen) = expected {
                assert_eq!(tribute::choose(&g, &pay, &m), Some(vec![chosen]), "{line}");
            }
        }
        let values = [body(&g, x).value, body(&g, y).value];
        for (i, wrong) in [values != [n(7), n(8)], choice != expected, selected != f[9]]
            .into_iter()
            .enumerate()
        {
            if wrong {
                if errors[i] < 4 {
                    eprintln!(
                        "{line} got {values:?} {choice:?} {selected} role {:?} plan {:?}",
                        spell::aura_role(g.object(source).unwrap()),
                        Plan::current(&g, source, &m).kind
                    );
                }
                errors[i] += 1;
            }
        }
    }
    assert_eq!(count, 2592);
    assert_eq!(errors, [0; 3]);
}
