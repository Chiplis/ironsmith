// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
#[test]
fn java_target_selection_order() {
    let mut cards = std::collections::HashMap::new();
    for symbol in b"aAlLcC" {
        let name = if symbol.is_ascii_uppercase() {
            "Distinct"
        } else {
            "Probe"
        };
        let def = match symbol.to_ascii_lowercase() {
            b'a' => compile(name, "Mana cost: {3}\nType: Artifact"),
            b'l' => compile(name, "Type: Land"),
            _ => creature(name, (2, 2)).mana_cost(mana(3)).build(),
        };
        cards.insert(*symbol, def);
    }
    let spell = compile(
        "Remove",
        "Mana cost: {1}\nType: Sorcery\nDestroy target permanent.",
    );
    let mut count = 0;
    for block in include_str!("selector.txt")
        .lines()
        .collect::<Vec<_>>()
        .chunks_exact(3)
    {
        let f: Vec<_> = block[0].split_whitespace().collect();
        let (mut g, p, q, _) = setup();
        let source = g.create_object_from_definition(&spell, p, Zone::Stack);
        let split = f[1].parse::<usize>().unwrap();
        let ids = f[0]
            .bytes()
            .enumerate()
            .map(|(i, key)| {
                Target::Object(g.create_object_from_definition(
                    &cards[&key],
                    if i < split { p } else { q },
                    Zone::Battlefield,
                ))
            })
            .collect::<Vec<_>>();
        for &line in block {
            let row: Vec<_> = line.split_whitespace().collect();
            let mut req = TargetRequirementContext::single("", ids.clone());
            req.max_targets = Some(row[2].parse().unwrap());
            let ctx = TargetsContext::new(p, source, "", vec![req]);
            let mut trial = simulation::Trial {
                actor: p,
                card_index: 0,
                path: Default::default(),
                continuation: None,
                failed: false,
                record: Some((source, Default::default())),
                alternatives: vec![],
                target_groups: None,
            };
            let mut first = vec![];
            trial.target_choices(&g, &ctx, &mut first);
            assert_eq!(
                trial.record.unwrap().1.targets.as_ref(),
                Some(&first),
                "{line}"
            );
            let groups = std::iter::once(first)
                .chain(
                    trial
                        .target_groups
                        .into_iter()
                        .flatten()
                        .map(|a| a.targets.unwrap()),
                )
                .map(|group| {
                    group
                        .iter()
                        .map(|t| ids.iter().position(|i| i == t).unwrap().to_string())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join(",");
            assert_eq!(groups, row[3], "{line}");
            count += 1;
        }
    }
    assert_eq!(count, 339);
}
