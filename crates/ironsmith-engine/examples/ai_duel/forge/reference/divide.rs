// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_divided_counter_search_and_replay() {
    let spell = compile(
        "Share",
        "Mana cost: {1}\nType: Sorcery\nDistribute four +1/+1 counters among any number of target creatures.",
    );
    let (mut g, p, _, _) = setup();
    let source = g.create_object_from_definition(&spell, p, Zone::Stack);
    let ids: Vec<_> = (1..=8)
        .map(|n| {
            Target::Object(g.create_object_from_definition(
                &creature("Probe", (n, 2)).build(),
                p,
                Zone::Battlefield,
            ))
        })
        .collect();
    let mut m = Memory::new(7);
    let mut plan = Plan::current(&g, source, &m);
    assert!(plan.distributed_counters);
    let mut count = 0;
    for line in include_str!("divide.txt").lines() {
        let mut fields = line.split_whitespace().map(|x| x.parse::<usize>().unwrap());
        let total = fields.next().unwrap();
        let limit = fields.next().unwrap();
        let expected = fields
            .collect::<Vec<_>>()
            .chunks_exact(2)
            .map(|x| (ids[x[0]], x[1] as u32))
            .collect::<Vec<_>>();
        assert!(expected.len() <= limit);
        let menu = expected
            .iter()
            .map(|&(target, _)| DistributeTarget {
                target,
                name: String::new(),
            })
            .collect();
        let mut c = DistributeContext::new(p, Some(source), "", total as u32, menu, 1);
        plan.announcement.targets = Some(expected.iter().map(|&(t, _)| t).collect());
        let trial = simulation::Trial {
            actor: p,
            card_index: 0,
            path: Default::default(),
            continuation: None,
            failed: false,
            record: Some((source, plan.announcement.clone())),
            alternatives: vec![],
            target_groups: None,
        };
        m.intent = None;
        let mut dm = ForgeController::for_trial(&g, p, &m, trial);
        assert_eq!(dm.decide_distribute(&g, &c), expected, "{line}");
        c.targets.reverse();
        m.intent = Some((source, plan.clone()));
        assert_eq!(distribute(&g, &c, &m).unwrap(), expected, "{line}");
        count += 1;
    }
    assert_eq!(count, 504);
}
