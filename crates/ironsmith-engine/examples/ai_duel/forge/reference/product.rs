// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_target_group_product() {
    let mut cases = 0;
    let (mut g, p, q, _) = setup();
    let unit = creature("Candidate", (2, 2)).mana_cost(mana(3)).build();
    let source = g.create_object_from_definition(&unit, p, Zone::Stack);
    let all: Vec<_> = (0..12)
        .map(|_| Target::Object(g.create_object_from_definition(&unit, q, Zone::Battlefield)))
        .collect();
    for line in include_str!("product.txt").lines() {
        let mut it = line.split_whitespace().map(|s| s.parse::<i64>().unwrap());
        let [n, a, b, count, total, expected] = std::array::from_fn(|_| it.next().unwrap());
        let ids = &all[..n as usize];
        let reqs = [a, b, 1]
            .into_iter()
            .take(count as usize)
            .map(|cap| {
                let mut req = TargetRequirementContext::single("", ids.to_vec());
                req.max_targets = Some(cap as usize);
                req
            })
            .collect();
        let ctx = TargetsContext::new(p, source, "", reqs);
        let mut hash = 7i64;
        let mut visited = 0;
        for assignment in simulation::announcement::TargetGroups::new(&g, &ctx, Default::default())
        {
            for target in assignment.targets.unwrap() {
                let i = ids.iter().position(|&x| x == target).unwrap();
                hash = hash.wrapping_mul(31).wrapping_add(i as i64);
            }
            hash = hash.wrapping_mul(31).wrapping_sub(1);
            visited += 1;
        }
        assert_eq!((visited, hash), (total, expected), "{line}");
        cases += visited;
    }
    assert_eq!(cases, 11520);
}
