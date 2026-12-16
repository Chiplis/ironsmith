// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_entry_copy_and_meld() {
    let sources=["",", except it isn't legendary"].map(|except|compile("Mirror",
        &format!("Mana cost: {{4}}\nType: Creature\nPower/Toughness: 0/0\nYou may have this creature enter as a copy of any creature on the battlefield{}.",except)));
    let defs: Vec<_> = (0..12)
        .map(|i| {
            let size = 1 + i % 6;
            let c = creature("Unit", (size, size)).mana_cost(mana(3));
            (if i >= 6 {
                c.supertypes(vec![ironsmith::Supertype::Legendary])
            } else {
                c
            })
            .build()
        })
        .collect();
    let first = creature("Hanweir Battlements", (2, 2)).build();
    let second = creature("Hanweir Garrison", (3, 3)).build();
    let mut counts = [0; 2];
    for line in include_str!("clone.txt").lines() {
        let mut words = line.split_whitespace();
        let action = words.next().unwrap();
        let f: Vec<_> = words.map(|s| s.parse::<usize>().unwrap()).collect();
        let (mut g, p, q, _) = setup_profile(Profile::Default);
        if action == "meld" {
            let state = f[0];
            let id = g.create_object_from_definition(&first, p, Zone::Battlefield);
            if state & 1 != 0 {
                g.object_mut(id).unwrap().owner = q;
            }
            if state & 8 == 0 || state & 4 != 0 {
                let other = g.create_object_from_definition(
                    &second,
                    if state & 4 != 0 { q } else { p },
                    Zone::Battlefield,
                );
                g.object_mut(other).unwrap().owner = if state & 2 != 0 { q } else { p };
            }
            assert_eq!(merge::meld(&g, p, id), f[1] != 0, "{line}");
            counts[1] += 1;
            continue;
        }
        let source = g.create_object_from_definition(&sources[f[0]], p, Zone::Hand);
        let mut options = vec![SelectableOption::new(2, "")];
        for (i, &code) in f[2..].iter().enumerate() {
            let id = g.create_object_from_definition(
                &defs[code % 12],
                if code < 12 { p } else { q },
                Zone::Battlefield,
            );
            options.push(SelectableOption::new(3 + i * 2, "").with_object(id));
        }
        let menu = SelectOptionsContext::new(
            p,
            Some(source),
            "Choose what to copy as this permanent enters",
            options,
            1,
            1,
        );
        let got = choices::options(&g, &menu, &mut Memory::default());
        assert_eq!(got, Some(vec![3 + 2 * f[1]]), "{line}");
        counts[0] += 1;
    }
    assert_eq!(counts, [1024, 16]);
}
