// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;

#[test]
fn java_paid_and_floating_mana() {
    let costs = ["", "{1}, ", "{2}, ", "{3}, "].map(|cost| {
        compile(
            "Battery",
            &format!("Mana cost: {{3}}\nType: Artifact\n{cost}{{T}}: Add {{C}}{{C}}{{C}}."),
        )
    });
    let extra = [
        land("Forest", ironsmith::Subtype::Forest),
        compile("Site", "Type: Land\n{T}: Add {G} or {U}."),
        compile("Ring", "Mana cost: {1}\nType: Artifact\n{T}: Add {C}{C}."),
    ];
    let mut cases = 0;
    let mut misses = vec![];
    for line in include_str!("available.txt").lines() {
        let mut it = line.split_whitespace().map(|x| x.parse::<usize>().unwrap());
        let [floating, n, kind, fast, mask, expected] = std::array::from_fn(|_| it.next().unwrap());
        let (mut g, p, _, _) = setup();
        g.players[p.index()]
            .mana_pool
            .add(ironsmith::ManaSymbol::Blue, floating as u32);
        for i in 0..n + usize::from(fast > 0) {
            let def = if i < n {
                &costs[kind]
            } else {
                &extra[fast - 1]
            };
            let id = g.create_object_from_definition(def, p, Zone::Battlefield);
            if (mask >> i) & 1 == 1 {
                g.tap(id);
            }
        }
        let estimate = Lands::new(&g, p).available;
        if estimate != expected as i32 {
            misses.push((line, estimate));
        }
        cases += 1;
    }
    assert_eq!(cases, 1680);
    assert!(
        misses.is_empty(),
        "{} misses, first {:?}",
        misses.len(),
        misses.iter().take(8).collect::<Vec<_>>()
    );
}
