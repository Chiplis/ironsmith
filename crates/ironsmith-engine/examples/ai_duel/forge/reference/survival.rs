// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{ManaCost, Subtype};

#[test]
fn java_discard_then_search_for_a_creature() {
    let mut defs = vec![land("Forest", Subtype::Forest)];
    for n in 1..=7 {
        let b = creature(&format!("Threat{n}"), (n, n)).mana_cost(ManaCost::from_generic(n as _));
        defs.push(if n == 3 { b.haste() } else { b }.build());
    }
    defs.push(compile("Rescue","Mana cost: {1}\nType: Sorcery\nPut target creature card from a graveyard onto the battlefield under your control. You lose life equal to its mana value."));
    let source = compile(
        "Evolution",
        "Mana cost: {1}{G}\nType: Enchantment\n{G}, Discard a creature card: Search your library for a creature card, reveal that card, put it into your hand, then shuffle.",
    );
    let def = |ch: u8| &defs[if ch == b'R' { 8 } else { (ch - b'0') as usize }];
    let mut count = 0;
    let mut errors = vec![];
    for line in include_str!("survival.txt").lines() {
        count += 1;
        let f: Vec<_> = line.split_whitespace().collect();
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 8;
        g.turn.active_player = q;
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::End);
        let id = g.create_object_from_definition(&source, p, Zone::Battlefield);
        assert!(survival::source(&g, id), "{:?}", source.abilities);
        let mut registered = vec![source.clone()];
        let mut forest = None;
        for _ in 0..f[2].parse::<u32>().unwrap() {
            registered.push(defs[0].clone());
            forest = Some(g.create_object_from_definition(&defs[0], p, Zone::Battlefield));
        }
        let mut group = |s: &str, z: Zone| {
            s.bytes()
                .filter(|&c| c != b'-')
                .map(|ch| {
                    let d = def(ch);
                    registered.push(d.clone());
                    let obj = g.create_object_from_definition(d, p, z);
                    let mut option = SelectableObject::new(obj, d.name());
                    option.legal = ch != b'0' && ch != b'R';
                    option
                })
                .collect::<Vec<_>>()
        };
        let hand = group(f[0], Zone::Hand);
        let pool = group(f[1], Zone::Library);
        let mut ai = ForgeController::new(7);
        registered.sort_by_key(|d| d.name().to_owned());
        ai.set_seat(p, Profile::Default, &registered);
        let act = LegalAction::ActivateAbility {
            source: id,
            ability_index: 0,
        };
        let c = PriorityContext::new(&g, p, vec![act.clone(), LegalAction::PassPriority]).unwrap();
        let mut got = [-1, -1];
        if ai.decide_priority(&g, &c) == act {
            for (i, candidates) in [hand, pool].into_iter().enumerate() {
                let mut c = SelectObjectsContext::new(
                    p,
                    Some(id),
                    "",
                    candidates,
                    usize::from(i == 0),
                    Some(1),
                );
                c.private_search = i == 1;
                if let [chosen] = ai.decide_objects(&g, &c).as_slice() {
                    got[i] = c
                        .candidates
                        .iter()
                        .position(|item| item.id == *chosen)
                        .unwrap() as i32;
                    if i == 0 {
                        g.move_object_by_effect(*chosen, Zone::Graveyard);
                        g.tap(forest.unwrap());
                    }
                }
            }
        }
        if got != [f[3].parse::<i32>().unwrap(), f[4].parse::<i32>().unwrap()] {
            errors.push(format!("{line} got {got:?}"))
        }
    }
    assert_eq!(count, 1050);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(16)]
    );
}
