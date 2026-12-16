// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_card_choice_order_and_replay() {
    let defs = ["A", "B", "C", "D"].map(|name| creature(name, (2, 2)).mana_cost(mana(3)).build());
    let card = compile("Offering", "Mana cost: {1}\nType: Sorcery\nDraw a card.");
    let mut count = 0;
    for line in include_str!("distinct.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let (mut g, p, _, _) = setup();
        let source = g.create_object_from_definition(&card, p, Zone::Stack);
        let mut menu = |pattern: &str, zone| {
            let candidates = pattern
                .bytes()
                .map(|ch| {
                    let def = &defs[(ch - b'A') as usize];
                    let id = g.create_object_from_definition(def, p, zone);
                    SelectableObject::new(id, def.name())
                })
                .collect();
            let mut c = SelectObjectsContext::new(
                p,
                Some(source),
                if zone == Zone::Battlefield {
                    "Choose a creature to sacrifice"
                } else {
                    ""
                },
                candidates,
                1,
                Some(1),
            );
            c.private_search = zone == Zone::Library;
            c
        };
        let a = menu(f[0], Zone::Battlefield);
        let b = menu(f[1], Zone::Library);
        let mut pending = vec![simulation::Announcement::default()];
        let mut result = vec![];
        while let Some(plan) = pending.pop() {
            let mut t = simulation::Trial {
                actor: p,
                card_index: 0,
                path: Default::default(),
                continuation: None,
                failed: false,
                record: Some((source, plan)),
                alternatives: vec![],
                target_groups: None,
            };
            let x = t.card_choice(&g, &a).unwrap();
            let y = t.card_choice(&g, &b).unwrap();
            assert!(!t.failed);
            let mut m = Memory::new(7);
            let mut replay = Plan::default();
            replay.announcement = t.record.unwrap().1;
            m.intent = Some((source, replay));
            for (ctx, chosen) in [(&a, x), (&b, y)] {
                let mut live = ctx.clone();
                live.candidates.reverse();
                let id = objects(&g, &live, &mut m).unwrap()[0];
                assert_eq!(g.object(id).unwrap().name, g.object(chosen).unwrap().name);
            }
            let index = |c: &SelectObjectsContext, id| {
                c.candidates.iter().position(|o| o.id == id).unwrap()
            };
            result.push(format!("{}{}", index(&a, x), index(&b, y)));
            t.alternatives
                .sort_by_key(simulation::Announcement::choice_order);
            pending.extend(t.alternatives.into_iter().rev());
            assert!(result.len() <= 16);
        }
        assert_eq!(result.join(","), f[2], "{line}");
        count += 1;
    }
    assert_eq!(count, 54);
}
